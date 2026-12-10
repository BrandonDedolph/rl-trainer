//! Frame pacing and input-to-display latency measurements (brief §6 M1b:
//! "measure input-to-display latency early and keep it low").
//!
//! What's measured, per frame and per input event:
//! - frame time (start to start) and how many 120 Hz sim ticks the frame ran;
//! - tick lateness: how long after its due time each tick actually ran;
//! - per gamepad press: event time (kernel timestamp) -> the tick that reads
//!   it -> the end of the first frame that draws that tick (present returned)
//!   -> plus what interpolation still holds back in that frame.
//!
//! What happens after `present` (the compositor's repaint and scanout) can't
//! be seen from inside the app; it's reported as a modelled estimate.
//!
//! The summary shows in the debug panel. `RLT_PERF_LOG=<seconds>` also prints
//! one to stdout every that many seconds.

use std::{
    collections::VecDeque,
    time::{Duration, Instant, SystemTime},
};

use bevy::{
    prelude::*,
    time::{TimeSystems, TimeUpdateStrategy},
};

use crate::{
    Settings,
    sim::{Sim, TICK_RATE},
    view::ViewState,
};

/// Data kept for summaries (seconds).
const KEEP_S: f64 = 10.0;
/// Window the debug panel summarizes (seconds).
const HUD_WINDOW_S: f64 = 2.0;
const HUD_REFRESH_S: f64 = 0.5;

pub struct PacingPlugin;

impl Plugin for PacingPlugin {
    fn build(&self, app: &mut App) {
        let log_every = std::env::var("RLT_PERF_LOG")
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|&s| s > 0.0)
            .map(Duration::from_secs_f64);
        let cap = app.world().resource::<Settings>().display.frame_cap;
        let frame_period = (cap > 0.0).then(|| Duration::from_secs_f64(1.0 / f64::from(cap)));
        let per_tick = f64::from(cap) / TICK_RATE;
        let lock_to_ticks = cap > 0.0 && (per_tick - per_tick.round()).abs() < 1e-3;
        app.insert_resource(Pacing { log_every, frame_period, lock_to_ticks, ..default() })
            .add_systems(First, frame_boundary.before(TimeSystems))
            .add_systems(Last, frame_end_state);
    }
}

struct Frame {
    start: Instant,
    /// Start to start.
    interval_ms: f32,
    /// End of update -> `present` returned (extract, render, acquire, present).
    render_ms: f32,
    ticks: u32,
}

/// One gamepad press, followed until the screen.
struct InputSample {
    at: Instant,
    /// Event (kernel timestamp) -> read by a sim tick.
    read_ms: f32,
    /// Event -> present of the first frame drawing that tick.
    present_ms: f32,
    /// Part of the tick's change interpolation hadn't shown yet in that frame.
    interp_ms: f32,
}

struct PendingInput {
    event: Instant,
    read: Instant,
    tick: u64,
}

#[derive(Default, Clone)]
pub struct Summary {
        pub fps: f32,
    pub frame_p50: f32,
    pub frame_p95: f32,
    pub frame_p99: f32,
    pub frame_max: f32,
    /// Share of frames longer than one sim tick (8.33 ms).
    pub frame_over_tick: f32,
    /// End of the app's update -> `present` returned: where the stalls were.
    pub render_p99: f32,
    /// Share of frames that ran 0, 1, 2, 3+ ticks.
    pub ticks_per_frame: [f32; 4],
    pub late_p50: f32,
    pub late_p99: f32,
    pub late_max: f32,
    pub inputs: usize,
    pub read_p50: f32,
    pub read_p99: f32,
    pub present_p50: f32,
    pub present_p99: f32,
    pub interp_mean: f32,
    pub total_p50: f32,
    pub total_p99: f32,
}

impl Summary {
    /// Short lines for the debug panel (and, joined, the stdout log).
    pub fn lines(&self) -> [String; 7] {
        let [t0, t1, t2, t3] = self.ticks_per_frame.map(|f| f * 100.0);
        [
            format!(
                "frame ms p50 {:.2} p95 {:.2} p99 {:.2} max {:.2}",
                self.frame_p50, self.frame_p95, self.frame_p99, self.frame_max
            ),
            format!(
                "  >8.3ms {:.1}%  {:.0} fps  render p99 {:.2}",
                self.frame_over_tick * 100.0,
                self.fps,
                self.render_p99
            ),
            format!("ticks/frame 0:{t0:.0}% 1:{t1:.0}% 2:{t2:.1}% 3+:{t3:.1}%"),
            format!("tick late ms p50 {:.2} p99 {:.2} max {:.2}", self.late_p50, self.late_p99, self.late_max),
            format!("press->tick ms p50 {:.2} p99 {:.2}  (n={})", self.read_p50, self.read_p99, self.inputs),
            format!("press->present ms p50 {:.2} p99 {:.2}", self.present_p50, self.present_p99),
            format!(
                "+interp {:.2} = full p50 {:.2} p99 {:.2} (+compositor)",
                self.interp_mean, self.total_p50, self.total_p99
            ),
        ]
    }
}

#[derive(Resource, Default)]
pub struct Pacing {
    frames: VecDeque<Frame>,
    late_ms: VecDeque<(Instant, f32)>,
    inputs: VecDeque<InputSample>,
    pending: Vec<PendingInput>,
    frame_start: Option<Instant>,
    ticks_this_frame: u32,
    /// Interpolation fraction and newest tick of the frame being drawn.
    alpha: f32,
    newest_tick: u64,
    update_end: Option<Instant>,
    /// Latest summary for the debug panel.
    pub hud: Summary,
    hud_at: Option<Instant>,
    log_every: Option<Duration>,
    log_at: Option<Instant>,
    /// Frame cap: the shortest time between frame starts.
    frame_period: Option<Duration>,
    /// The cap is a whole multiple of the tick rate: align frames to ticks.
    lock_to_ticks: bool,
    next_start: Option<Instant>,
}

impl Pacing {
    /// A sim tick ran `late` after its due time.
    pub fn on_tick(&mut self, late: Duration) {
        self.ticks_this_frame += 1;
        self.late_ms.push_back((Instant::now(), ms(late)));
    }

    /// A tick (number `tick`) read a gamepad press that happened at `event`.
    pub fn on_press(&mut self, event: SystemTime, tick: u64) {
        let (now, wall) = (Instant::now(), SystemTime::now());
        let age = wall.duration_since(event).unwrap_or_default();
        self.pending.push(PendingInput { event: now.checked_sub(age).unwrap_or(now), read: now, tick });
    }

    fn summarize(&self, now: Instant, window: Duration) -> Summary {
        let since = now.checked_sub(window).unwrap_or(now);
        let frames: Vec<&Frame> = self.frames.iter().filter(|f| f.start >= since).collect();
        let mut s = Summary::default();
        if frames.is_empty() {
            return s;
        }
        let mut ft: Vec<f32> = frames.iter().map(|f| f.interval_ms).collect();
        let total_ms: f32 = ft.iter().sum();
        s.fps = frames.len() as f32 * 1000.0 / total_ms.max(1e-3);
        s.frame_over_tick = ft.iter().filter(|&&t| t > TICK_MS).count() as f32 / ft.len() as f32;
        (s.frame_p50, s.frame_p95, s.frame_p99, s.frame_max) =
            (pct(&mut ft, 0.5), pct(&mut ft, 0.95), pct(&mut ft, 0.99), pct(&mut ft, 1.0));
        let mut ren: Vec<f32> = frames.iter().map(|f| f.render_ms).collect();
        s.render_p99 = pct(&mut ren, 0.99);
        for f in &frames {
            s.ticks_per_frame[(f.ticks as usize).min(3)] += 1.0 / frames.len() as f32;
        }

        let mut late: Vec<f32> = self.late_ms.iter().filter(|(t, _)| *t >= since).map(|&(_, l)| l).collect();
        (s.late_p50, s.late_p99, s.late_max) = (pct(&mut late, 0.5), pct(&mut late, 0.99), pct(&mut late, 1.0));

        let inputs: Vec<&InputSample> = self.inputs.iter().filter(|i| i.at >= since).collect();
        s.inputs = inputs.len();
        if !inputs.is_empty() {
            let col = |f: fn(&InputSample) -> f32| inputs.iter().map(|i| f(i)).collect::<Vec<f32>>();
            let mut read = col(|i| i.read_ms);
            let mut present = col(|i| i.present_ms);
            let mut total = col(|i| i.present_ms + i.interp_ms);
            s.interp_mean = col(|i| i.interp_ms).iter().sum::<f32>() / inputs.len() as f32;
            (s.read_p50, s.read_p99) = (pct(&mut read, 0.5), pct(&mut read, 0.99));
            (s.present_p50, s.present_p99) = (pct(&mut present, 0.5), pct(&mut present, 0.99));
            (s.total_p50, s.total_p99) = (pct(&mut total, 0.5), pct(&mut total, 0.99));
        }
        s
    }
}

const TICK_MS: f32 = (1000.0 / TICK_RATE) as f32;

fn ms(d: Duration) -> f32 {
    d.as_secs_f32() * 1000.0
}

/// Percentile (0..=1) by nearest rank; sorts `v`.
fn pct(v: &mut [f32], p: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f32::total_cmp);
    let i = ((p * v.len() as f32).ceil() as usize).clamp(1, v.len()) - 1;
    v[i]
}

/// Runs first thing in a frame: the previous frame has just presented.
/// With a frame cap it waits here, *before* the frame reads input and runs
/// its ticks, so the wait never makes input older.
fn frame_boundary(
    mut pacing: ResMut<Pacing>,
    mut strategy: ResMut<TimeUpdateStrategy>,
    real: Res<Time<Real>>,
    fixed: Res<Time<Fixed>>,
) {
    let p = &mut *pacing;
    let end = Instant::now();

    // Close the previous frame: its presses have reached `present`.
    if p.frame_start.is_some() {
        let tick_s = 1.0 / TICK_RATE as f32;
        for i in p.pending.drain(..) {
            // The newest tick is drawn `alpha` of the way from the previous
            // state; an older one is already fully in the drawn state.
            let interp = if i.tick == p.newest_tick { (1.0 - p.alpha) * tick_s * 1000.0 } else { 0.0 };
            p.inputs.push_back(InputSample {
                at: end,
                read_ms: ms(i.read - i.event),
                present_ms: ms(end - i.event),
                interp_ms: interp,
            });
        }
    }

    if let Some(period) = p.frame_period {
        let mut next = p.next_start.unwrap_or(end);
        // A cap that's a multiple of the tick rate (240, 360, ...) is
        // phase-locked to the sim clock: one frame starts right when a tick
        // falls due, so that tick (and the input it reads) never waits for
        // the next frame.
        if p.lock_to_ticks
            && let Some(last) = real.last_update()
        {
            // (A hair after the due time, so the tick is surely due by then.)
            let due = last + fixed.timestep().saturating_sub(fixed.overstep()) + Duration::from_micros(50);
            next = snap_to_grid(next, due, period);
        }
        wait_until(next);
        let now = Instant::now();
        // Keep a steady cadence; start over after falling a whole frame behind.
        p.next_start = Some(if now > next + period { now + period } else { next + period });
        // Otherwise Bevy's clock reads the end of the previous frame, before the wait.
        *strategy = TimeUpdateStrategy::ManualInstant(now);
    }

    // Open this frame.
    let now = Instant::now();
    if let Some(prev) = p.frame_start {
        let ticks = std::mem::take(&mut p.ticks_this_frame);
        // Ticks are counted where they ran: in the previous frame.
        let upd = p.update_end.take().unwrap_or(end);
        p.frames.push_back(Frame {
            start: prev,
            interval_ms: ms(now - prev),
            render_ms: ms(end.saturating_duration_since(upd)),
            ticks,
        });
    }
    p.frame_start = Some(now);

    let keep = now.checked_sub(Duration::from_secs_f64(KEEP_S)).unwrap_or(now);
    while p.frames.front().is_some_and(|f| f.start < keep) {
        p.frames.pop_front();
    }
    while p.late_ms.front().is_some_and(|(t, _)| *t < keep) {
        p.late_ms.pop_front();
    }
    while p.inputs.front().is_some_and(|i| i.at < keep) {
        p.inputs.pop_front();
    }

    if p.hud_at.is_none_or(|t| now - t >= Duration::from_secs_f64(HUD_REFRESH_S)) {
        p.hud = p.summarize(now, Duration::from_secs_f64(HUD_WINDOW_S));
        p.hud_at = Some(now);
    }
    if let Some(every) = p.log_every {
        let at = *p.log_at.get_or_insert(now);
        if now - at >= every {
            let s = p.summarize(now, every);
            println!("[pacing] {}", s.lines().join(" | "));
            p.log_at = Some(now);
        }
    }
}

/// The first point of the grid `anchor + m * period` (any integer m) that is
/// no earlier than half a period before `t`.
fn snap_to_grid(t: Instant, anchor: Instant, period: Duration) -> Instant {
    let p = period.as_secs_f64();
    let d = if t >= anchor { (t - anchor).as_secs_f64() } else { -(anchor - t).as_secs_f64() };
    let m = ((d - 0.5 * p) / p).ceil();
    if m >= 0.0 { anchor + period.mul_f64(m) } else { anchor - period.mul_f64(-m) }
}

/// Sleep until about 1 ms before `t`, then spin: thread sleeps overshoot.
fn wait_until(t: Instant) {
    let slack = Duration::from_millis(1);
    let now = Instant::now();
    if t > now + slack {
        std::thread::sleep(t - now - slack);
    }
    while Instant::now() < t {
        std::hint::spin_loop();
    }
}

/// What this frame draws: the newest tick and the interpolation fraction.
fn frame_end_state(mut pacing: ResMut<Pacing>, sim: Res<Sim>, view: Res<ViewState>) {
    pacing.alpha = view.alpha;
    pacing.newest_tick = sim.tick;
    pacing.update_end = Some(Instant::now());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_rank_percentiles() {
        let mut v: Vec<f32> = (1..=100).map(|i| i as f32).collect();
        assert_eq!(pct(&mut v, 0.5), 50.0);
        assert_eq!(pct(&mut v, 0.99), 99.0);
        assert_eq!(pct(&mut v, 1.0), 100.0);
        assert_eq!(pct(&mut [], 0.5), 0.0);
    }

    #[test]
    fn grid_snapping() {
        let t0 = Instant::now() + Duration::from_secs(1);
        let ms = Duration::from_millis;
        let p = ms(4);
        // On the grid, or within half a period after a point: that point.
        assert_eq!(snap_to_grid(t0 + ms(8), t0, p), t0 + ms(8));
        assert_eq!(snap_to_grid(t0 + ms(9), t0, p), t0 + ms(8));
        // More than half a period after a point: the next one.
        assert_eq!(snap_to_grid(t0 + ms(11), t0, p), t0 + ms(12));
        // Before the anchor.
        assert_eq!(snap_to_grid(t0 - ms(5), t0, p), t0 - ms(4));
    }
}
