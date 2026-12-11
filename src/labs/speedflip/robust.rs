//! How forgiving a speedflip is: its time to ball under human execution error
//! (brief §13 "robustness is the score", §17.2 human execution model), and a
//! parallel coordinate search that can optimize for it.
//!
//! # Error model
//!
//! Humans time each input off the one before it (go → jump, the jump's
//! release, jump → dodge, dodge → cancel, …), so a [`HumanError`] shifts each
//! *interval* of the script by a whole number of ticks, independently,
//! uniform in ±`ticks`. The stick misses by up to ±`stick_deg` in angle at the
//! dodge and at the cancel (the magnitude is kept). A shift can produce what a
//! human really gets wrong: a cancel on the dodge's own tick (the dodge then
//! reads the stick back), or a dodge pressed while the first jump is still
//! held is clamped to one tick after its release (a human can't press a held
//! button).
//!
//! Every attempt under error is judged by its plain time to ball
//! ([`approach_ticks`]): a flip that goes wrong is slow on its own. Whether it
//! was still a clean speedflip ([`super::sim::is_proper`]) is counted apart.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::metrics::{MetricsConfig, TICK_MS, analyze};
use super::script::SpeedflipParams;
use super::sim::{Dim, TIMEOUT_TICKS, approach_ticks, dims, kickoff_arena, run_script, score};
use crate::config::Controls;
use crate::input::InputMap;
use crate::kickoff::Spawn;

/// Error ranges of one human (uniform, ±).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Jitter {
    pub ticks: i32,
    pub stick_deg: f32,
}

/// The default human (brief §17.2 "a few ticks per input event, a few
/// degrees"): ±2 ticks, ±5°.
pub const HUMAN: Jitter = Jitter { ticks: 2, stick_deg: 5.0 };
/// A tighter human: ±1 tick, ±5°.
pub const HUMAN_TIGHT: Jitter = Jitter { ticks: 1, stick_deg: 5.0 };

/// One attempt's execution error: ticks added to each interval of the
/// script, and degrees added to the stick's angle at the dodge and the
/// cancel (positive toward the flip side).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HumanError {
    pub jump_tick: i32,
    pub jump_hold: i32,
    pub dodge_delay: i32,
    pub preaim: i32,
    pub cancel_delay: i32,
    pub cancel_hold: i32,
    pub roll_start: i32,
    pub roll_ticks: i32,
    pub dodge_deg: f32,
    pub cancel_deg: f32,
}

/// Sets one interval's shift on a [`HumanError`].
pub type SetShift = fn(&mut HumanError, i32);

/// The timing fields of [`HumanError`], by name, for one-at-a-time windows.
pub const TIMING: [(&str, SetShift); 8] = [
    ("go->jump", |e, v| e.jump_tick = v),
    ("jump hold", |e, v| e.jump_hold = v),
    ("jump->dodge", |e, v| e.dodge_delay = v),
    ("pre-aim", |e, v| e.preaim = v),
    ("dodge->cancel", |e, v| e.cancel_delay = v),
    ("cancel hold", |e, v| e.cancel_hold = v),
    ("air roll press", |e, v| e.roll_start = v),
    ("air roll length", |e, v| e.roll_ticks = v),
];

/// `p` as executed with error `e` (not checked against the speedflip limits:
/// a human can leave them).
pub fn perturb(p: &SpeedflipParams, e: &HumanError) -> SpeedflipParams {
    let add = |v: u32, d: i32, lo: i32| (v as i32 + d).max(lo) as u32;
    let mut q = *p;
    q.jump_tick = add(p.jump_tick, e.jump_tick, 0);
    q.steer_ticks = p.steer_ticks.min(q.jump_tick);
    q.jump_hold = add(p.jump_hold, e.jump_hold, 1);
    q.dodge_delay = add(p.dodge_delay, e.dodge_delay, 0).max(q.jump_hold + 1);
    q.preaim = add(p.preaim, e.preaim, 0).min(q.dodge_delay);
    q.cancel_delay = add(p.cancel_delay, e.cancel_delay, 0);
    q.cancel_hold = add(p.cancel_hold, e.cancel_hold, 1);
    q.roll_start = p.roll_start + e.roll_start;
    q.roll_ticks = add(p.roll_ticks, e.roll_ticks, 0);
    q.dodge_angle_deg = p.dodge_angle_deg + e.dodge_deg;
    if e.cancel_deg != 0.0 {
        // The cancel stick (cancel_x, back cancel_pitch), turned by cancel_deg.
        let mag = p.cancel_x.hypot(p.cancel_pitch);
        let a = p.cancel_x.atan2(p.cancel_pitch) + e.cancel_deg.to_radians();
        (q.cancel_x, q.cancel_pitch) = (mag * a.sin(), mag * a.cos());
    }
    q
}

/// SplitMix64: a small deterministic generator (the samples must be the same
/// on every run so scores compare).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in -k..=k.
    fn ticks(&mut self, k: i32) -> i32 {
        (self.next() % (2 * k as u64 + 1)) as i32 - k
    }
    /// Uniform in -a..a.
    fn deg(&mut self, a: f32) -> f32 {
        ((self.next() >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0) * a
    }
}

/// `n` random errors from `jitter` (deterministic for a `seed`).
pub fn samples(n: usize, jitter: Jitter, seed: u64) -> Vec<HumanError> {
    let mut r = Rng(seed);
    let k = jitter.ticks;
    (0..n)
        .map(|_| HumanError {
            jump_tick: r.ticks(k),
            jump_hold: r.ticks(k),
            dodge_delay: r.ticks(k),
            preaim: r.ticks(k),
            cancel_delay: r.ticks(k),
            cancel_hold: r.ticks(k),
            roll_start: r.ticks(k),
            roll_ticks: r.ticks(k),
            dodge_deg: r.deg(jitter.stick_deg),
            cancel_deg: r.deg(jitter.stick_deg),
        })
        .collect()
}

/// Runs attempts from one kickoff on a few threads (each with its own arena:
/// RocketSim arenas don't cross threads).
pub struct Runner<'a> {
    pub spawn: Spawn,
    pub controls: &'a Controls,
    pub map: &'a InputMap,
    pub cfg: &'a MetricsConfig,
    pub threads: usize,
}

/// One attempt's outcome.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outcome {
    /// [`approach_ticks`] (fractional), or the timeout if it never got there.
    pub ticks: f32,
    /// [`score`]: the time, or 1000+ if it wasn't a proper speedflip.
    pub score: f32,
}

impl Outcome {
    pub fn proper(&self) -> bool {
        self.score < 1000.0
    }
}

impl Runner<'_> {
    /// Outcomes of `ps`, in order (unchecked against the speedflip limits).
    pub fn run(&self, ps: &[SpeedflipParams]) -> Vec<Outcome> {
        let next = AtomicUsize::new(0);
        let mut out = vec![Outcome { ticks: 0.0, score: 0.0 }; ps.len()];
        let chunks: Vec<Vec<(usize, Outcome)>> = std::thread::scope(|s| {
            let hs: Vec<_> = (0..self.threads.clamp(1, ps.len().max(1)))
                .map(|_| {
                    let next = &next;
                    s.spawn(move || {
                        // Reset in place rather than cloned per attempt (a
                        // clone costs as much as the attempt); the frames are
                        // the same as `sim::attempt`'s (checked by a test).
                        let (mut arena, car) = kickoff_arena(self.spawn, self.controls);
                        let start = arena.pin_mut().get_game_state();
                        let mut done = Vec::new();
                        loop {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            let Some(p) = ps.get(i) else { break };
                            arena.pin_mut().set_game_state(&start).expect("car exists");
                            let frames = run_script(&mut arena, car, &p.script(TIMEOUT_TICKS), self.map, TIMEOUT_TICKS);
                            let m = analyze(&frames, self.cfg);
                            let ticks = approach_ticks(&frames).unwrap_or(TIMEOUT_TICKS as f32);
                            done.push((i, Outcome { ticks, score: score(&frames, &m, self.cfg) }));
                        }
                        done
                    })
                })
                .collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        for (i, o) in chunks.into_iter().flatten() {
            out[i] = o;
        }
        out
    }

    /// The search objective for `ps`: the plain [`score`] (`errors` empty),
    /// or, for a proper flip, the mean time to ball over `errors`. Invalid
    /// parameter sets score infinity, improper ones their nominal score.
    pub fn objective(&self, ps: &[SpeedflipParams], errors: &[HumanError]) -> Vec<f32> {
        let valid: Vec<usize> = (0..ps.len()).filter(|&i| ps[i].valid()).collect();
        let nominal = self.run(&valid.iter().map(|&i| ps[i]).collect::<Vec<_>>());
        let mut out = vec![f32::INFINITY; ps.len()];
        for (&i, o) in valid.iter().zip(&nominal) {
            out[i] = o.score;
        }
        if errors.is_empty() {
            return out;
        }
        let proper: Vec<usize> = valid.iter().zip(&nominal).filter(|(_, o)| o.proper()).map(|(&i, _)| i).collect();
        let noisy: Vec<SpeedflipParams> =
            proper.iter().flat_map(|&i| errors.iter().map(move |e| perturb(&ps[i], e))).collect();
        let res = self.run(&noisy);
        for (k, &i) in proper.iter().enumerate() {
            let r = &res[k * errors.len()..(k + 1) * errors.len()];
            out[i] = r.iter().map(|o| o.ticks).sum::<f32>() / r.len() as f32;
        }
        out
    }

    /// [`super::sim::optimize`]'s coordinate search, with each parameter's
    /// grid run in parallel (the same result: the grid values of one
    /// parameter are all tried from the same point), minimizing
    /// [`Self::objective`] over `errors`.
    pub fn optimize(
        &self,
        start: SpeedflipParams,
        rounds: u32,
        dims: &[Dim],
        errors: &[HumanError],
        allowed: &dyn Fn(&SpeedflipParams) -> bool,
    ) -> (SpeedflipParams, f32) {
        let mut best = start;
        let mut best_score = self.objective(&[best], errors)[0];
        for _ in 0..rounds {
            let before = best_score;
            for d in dims {
                let cands: Vec<SpeedflipParams> = d
                    .grid
                    .iter()
                    .map(|&v| {
                        let mut p = best;
                        (d.set)(&mut p, v);
                        p
                    })
                    .filter(|p| *p != best && allowed(p))
                    .collect();
                for (p, s) in cands.iter().zip(self.objective(&cands, errors)) {
                    if s < best_score {
                        (best, best_score) = (*p, s);
                    }
                }
            }
            if best_score >= before - 1e-4 {
                break;
            }
        }
        (best, best_score)
    }

    /// How `p` holds up under `errors`.
    pub fn robustness(&self, p: &SpeedflipParams, errors: &[HumanError]) -> Robustness {
        let nominal = self.run(&[*p])[0];
        let res = self.run(&errors.iter().map(|e| perturb(p, e)).collect::<Vec<_>>());
        let mut loss: Vec<f32> = res.iter().map(|o| (o.ticks - nominal.ticks) * TICK_MS).collect();
        loss.sort_by(f32::total_cmp);
        let q = |f: f32| loss[((loss.len() - 1) as f32 * f).round() as usize];
        Robustness {
            nominal_ms: nominal.ticks * TICK_MS,
            mean_loss_ms: loss.iter().sum::<f32>() / loss.len() as f32,
            median_loss_ms: q(0.5),
            p90_loss_ms: q(0.9),
            worst_loss_ms: q(1.0),
            proper: res.iter().filter(|o| o.proper()).count() as f32 / res.len() as f32,
        }
    }

    /// One-at-a-time windows around `p`: for each timing interval, the
    /// shifts in -`span`..=`span` ticks that lose at most `ms` (the run of
    /// them around 0), and the same for the dodge and cancel stick angles in
    /// 1° steps up to ±`span_deg`.
    pub fn windows(&self, p: &SpeedflipParams, span: i32, span_deg: i32, ms: f32) -> Vec<Window> {
        let mut cases: Vec<(&'static str, i32, HumanError)> = Vec::new();
        for (name, set) in TIMING {
            for v in -span..=span {
                let mut e = HumanError::default();
                set(&mut e, v);
                cases.push((name, v, e));
            }
        }
        for v in -span_deg..=span_deg {
            cases.push(("dodge stick angle", v, HumanError { dodge_deg: v as f32, ..Default::default() }));
            cases.push(("cancel stick angle", v, HumanError { cancel_deg: v as f32, ..Default::default() }));
        }
        let res = self.run(&cases.iter().map(|c| perturb(p, &c.2)).collect::<Vec<_>>());
        let nominal = res[cases.iter().position(|c| c.1 == 0).expect("0 shift")].ticks;
        let mut names: Vec<&str> = Vec::new();
        for c in &cases {
            if !names.contains(&c.0) {
                names.push(c.0);
            }
        }
        names
            .into_iter()
            .map(|name| {
                let row: Vec<(i32, f32, bool)> = cases
                    .iter()
                    .zip(&res)
                    .filter(|(c, _)| c.0 == name)
                    .map(|(c, o)| (c.1, (o.ticks - nominal) * TICK_MS, o.proper()))
                    .collect();
                let ok = |v: i32| row.iter().find(|r| r.0 == v).is_some_and(|r| r.1 <= ms);
                let (mut lo, mut hi) = (0, 0);
                while ok(lo - 1) {
                    lo -= 1;
                }
                while ok(hi + 1) {
                    hi += 1;
                }
                let at = |v: i32| row.iter().find(|r| r.0 == v).map_or(f32::NAN, |r| r.1);
                let edge = if name.ends_with("angle") { 5 } else { 2 };
                Window { name, lo, hi, early: at(-edge), late: at(edge) }
            })
            .collect()
    }
}

/// [`dims`] with every grid thinned to about 40 values (for the search under
/// error, which runs each candidate many times; a last round on the full
/// grids refines it).
pub fn coarse_dims() -> Vec<Dim> {
    dims()
        .into_iter()
        .map(|mut d| {
            let k = d.grid.len().div_ceil(40);
            d.grid = d.grid.iter().copied().step_by(k).collect();
            d
        })
        .collect()
}

/// Time lost under random error, relative to the flip done exactly.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Robustness {
    /// The flip done exactly (ms to [`super::sim::APPROACH_DIST`] from the ball).
    pub nominal_ms: f32,
    pub mean_loss_ms: f32,
    pub median_loss_ms: f32,
    pub p90_loss_ms: f32,
    pub worst_loss_ms: f32,
    /// Share of the attempts that were still clean speedflips.
    pub proper: f32,
}

impl Robustness {
    /// The expected time to ball under error.
    pub fn mean_ms(&self) -> f32 {
        self.nominal_ms + self.mean_loss_ms
    }
}

/// One input's tolerance: shifts `lo..=hi` (ticks or degrees) lose at most
/// the window's ms; `early` / `late` are the losses at -2 / +2 ticks (±5° for
/// the stick angles; NaN if not tried).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Window {
    pub name: &'static str,
    pub lo: i32,
    pub hi: i32,
    pub early: f32,
    pub late: f32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::labs::speedflip::{ideal::ideal, script::Side};

    #[test]
    fn perturb_shifts_intervals_and_angles() {
        let p = ideal(Spawn::Center, Side::Left);
        assert_eq!(perturb(&p, &HumanError::default()), p);
        let e = HumanError { dodge_delay: 2, cancel_delay: -5, dodge_deg: 5.0, ..Default::default() };
        let q = perturb(&p, &e);
        assert_eq!((q.dodge_delay, q.cancel_delay), (p.dodge_delay + 2, 0));
        assert!((q.dodge_angle_deg - p.dodge_angle_deg - 5.0).abs() < 1e-5);
        // A dodge pressed before the first jump's release waits for it.
        let q = perturb(&p, &HumanError { jump_hold: 20, ..Default::default() });
        assert_eq!(q.dodge_delay, q.jump_hold + 1);
        // The cancel stick turns, its length kept.
        let q = perturb(&p, &HumanError { cancel_deg: 5.0, ..Default::default() });
        assert!((q.cancel_x.hypot(q.cancel_pitch) - p.cancel_x.hypot(p.cancel_pitch)).abs() < 1e-5);
        assert!((q.cancel_x.atan2(q.cancel_pitch) - p.cancel_x.atan2(p.cancel_pitch) - 5f32.to_radians()).abs() < 1e-5);
    }

    /// The runner's reset-in-place attempts give `sim::attempt`'s outcomes.
    #[test]
    fn runner_matches_attempt() {
        use crate::labs::speedflip::sim::{attempt, init_rocketsim, user_controls};
        if !init_rocketsim() {
            return;
        }
        let controls = user_controls();
        let map = InputMap::scripted(controls.clone());
        let cfg = MetricsConfig { dodge_deadzone: controls.dodge_deadzone, ..Default::default() };
        let spawn = Spawn::DiagonalRight;
        let run = Runner { spawn, controls: &controls, map: &map, cfg: &cfg, threads: 2 };
        let p0 = ideal(spawn, Side::Right);
        let ps: Vec<SpeedflipParams> = samples(6, HUMAN, 5).iter().map(|e| perturb(&p0, e)).collect();
        let (arena, car) = kickoff_arena(spawn, &controls);
        for (p, o) in ps.iter().zip(run.run(&ps)) {
            let frames = attempt(&arena, car, p, &map);
            let want = approach_ticks(&frames).unwrap_or(TIMEOUT_TICKS as f32);
            assert_eq!(o.ticks, want);
            assert_eq!(o.score, score(&frames, &analyze(&frames, &cfg), &cfg));
        }
    }

    #[test]
    fn samples_are_deterministic_and_in_range() {
        let a = samples(200, HUMAN, 7);
        assert_eq!(a, samples(200, HUMAN, 7));
        assert_ne!(a, samples(200, HUMAN, 8));
        assert!(a.iter().all(|e| e.dodge_delay.abs() <= 2 && e.dodge_deg.abs() <= 5.0));
        // Every shift in -2..=2 turns up.
        for v in -2..=2 {
            assert!(a.iter().any(|e| e.cancel_delay == v));
        }
    }
}
