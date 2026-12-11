//! You against the ghost: two kickoff recordings side by side (brief §1, §8),
//! phase by phase, and how far apart the cars are on every tick.
//!
//! Both are measured with the lab's metrics ([`analyze`]) from their go
//! ([`ghost::go_frame`]), so the numbers are the ones `speedflip_user`
//! prints. Times to ball are [`approach_ticks`] (sub-tick, to 200 uu from
//! the ball's centre), the lab's ranking measure.
//!
//! **Progress** is how much closer to the ball's go position the car is than
//! at go (uu). The **gap** is the ghost's progress minus yours; **time
//! behind** is how much earlier the ghost had got as far as you are now
//! (ms, positive = you are behind). Measured at your own phase markers, it
//! says where the time goes: before the jump, in the jump, from the dodge to
//! the landing, and from the landing to the ball.

use super::metrics::{MetricsConfig, SpeedflipMetrics, TICK_MS, analyze};
use super::rlrec;
use super::sim::approach_ticks;
use crate::record::{
    Recording,
    ghost::{self, Alignment},
};

/// One side of the comparison.
#[derive(Debug, Clone)]
pub struct Run {
    pub name: String,
    /// The recording's go frame; metric tick `i` is frame `go + 1 + i`.
    pub go: usize,
    pub metrics: SpeedflipMetrics,
    /// Time to 200 uu from the ball, ms from go.
    pub approach_ms: Option<f32>,
    /// Per recording frame: progress toward the ball (uu) and speed (uu/s).
    pub progress: Vec<f32>,
    pub speed: Vec<f32>,
    /// Per recording frame: how far the car is off the straight line from
    /// its go position to the ball's (uu, + = left of it, horizontal).
    pub off_line: Vec<f32>,
    /// Boost pads picked up between go and the touch (boost going up).
    pub pads: u32,
}

impl Run {
    pub fn new(rec: &Recording, name: &str) -> Self {
        let go = ghost::go_frame(rec);
        let cfg = MetricsConfig { dodge_deadzone: rec.header.car.dodge_deadzone, ..Default::default() };
        let frames = rlrec::frames(rec, go + 1, rec.frames.len());
        let metrics = analyze(&frames, &cfg);
        let approach_ms = approach_ticks(&frames).map(|t| t * TICK_MS);
        let target = rec.frames[go].ball.pos;
        let dist = |p: [f32; 3]| ((p[0] - target[0]).powi(2) + (p[1] - target[1]).powi(2) + (p[2] - target[2]).powi(2)).sqrt();
        let d0 = dist(rec.frames[go].car.pos);
        let progress = rec.frames.iter().map(|f| d0 - dist(f.car.pos)).collect();
        let speed = rec.frames.iter().map(|f| f.car.speed()).collect();
        let start = rec.frames[go].car.pos;
        let (dx, dy) = (target[0] - start[0], target[1] - start[1]);
        let len = dx.hypot(dy).max(1e-3);
        // RL's frame is left-handed: facing +y, left is +x. Left of the line is +.
        let off_line = rec.frames.iter().map(|f| ((f.car.pos[0] - start[0]) * dy - (f.car.pos[1] - start[1]) * dx) / len).collect();
        let end = metrics.contact.map_or(rec.frames.len(), |c| go + 1 + c.tick as usize).min(rec.frames.len());
        let pads = (go + 1..end).filter(|&k| rec.frames[k].car.boost > rec.frames[k - 1].car.boost + 0.5).count() as u32;
        Self { name: name.to_owned(), go, metrics, approach_ms, progress, speed, off_line, pads }
    }

    /// Recording frame of metric tick `i`.
    pub fn frame_of(&self, tick: u32) -> usize {
        self.go + 1 + tick as usize
    }

    /// First touch's recording frame.
    pub fn touch_frame(&self) -> Option<usize> {
        self.metrics.contact.map(|c| self.frame_of(c.tick))
    }
}

/// One row of the per-phase table.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub phase: &'static str,
    pub you: String,
    pub ghost: String,
    /// The difference in plain words ("you 4 ticks later").
    pub diff: String,
}

/// How far apart the cars are on one frame of the timeline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gap {
    /// The ghost's progress minus yours, uu (+ = the ghost is ahead).
    pub along_uu: f32,
    /// How much earlier the ghost had got as far as you are now, ms (+ =
    /// you're behind). `None` once you're further than the ghost ever got.
    pub behind_ms: Option<f32>,
    pub you_speed: f32,
    pub ghost_speed: f32,
}

/// Time lost in one stretch of your attempt (between two of your markers).
#[derive(Debug, Clone, PartialEq)]
pub struct Stretch {
    pub name: &'static str,
    /// Recording frames (yours) it runs over.
    pub from: usize,
    pub to: usize,
    /// Time behind the ghost added over it, ms (+ = lost).
    pub lost_ms: f32,
}

#[derive(Debug, Clone)]
pub struct Comparison {
    pub you: Run,
    pub ghost: Run,
    pub align: Alignment,
    pub rows: Vec<Row>,
    pub stretches: Vec<Stretch>,
    /// You minus the ghost, ms to the ball (+ = the ghost is faster).
    pub verdict_ms: Option<f32>,
    /// The headline, in plain words.
    pub verdict: String,
    /// Where most of it goes, in plain words.
    pub biggest: String,
}

fn ticks(n: u32) -> String {
    format!("{n} {} ({:.0} ms)", if n == 1 { "tick" } else { "ticks" }, n as f32 * TICK_MS)
}

fn side(deg: f32) -> String {
    if deg.abs() < 0.5 { "straight".into() } else { format!("{:.0}° {}", deg.abs(), if deg < 0.0 { "left" } else { "right" }) }
}

fn roll_name(r: f32) -> &'static str {
    if r < -0.5 {
        "left"
    } else if r > 0.5 {
        "right"
    } else {
        "none"
    }
}

/// "you 4 ticks later" / "same".
fn tick_diff(you: i64, ghost: i64, more: &str, less: &str) -> String {
    match you - ghost {
        0 => "same".into(),
        d if d > 0 => format!("you {d} {} {more}", if d == 1 { "tick" } else { "ticks" }),
        d => format!("you {} {} {less}", -d, if d == -1 { "tick" } else { "ticks" }),
    }
}

fn opt<T>(v: Option<T>, f: impl Fn(T) -> String) -> String {
    v.map_or_else(|| "-".into(), f)
}

/// "you 2 fewer" / "same".
fn tick_diff_n(you: i64, ghost: i64) -> String {
    match you - ghost {
        0 => "same".into(),
        d if d > 0 => format!("you {d} more"),
        d => format!("you {} fewer", -d),
    }
}

impl Comparison {
    pub fn new(you_rec: &Recording, you_name: &str, ghost_rec: &Recording, ghost_name: &str, align: Alignment) -> Self {
        let you = Run::new(you_rec, you_name);
        let ghost = Run::new(ghost_rec, ghost_name);
        let mut c = Self {
            you,
            ghost,
            align,
            rows: Vec::new(),
            stretches: Vec::new(),
            verdict_ms: None,
            verdict: String::new(),
            biggest: String::new(),
        };
        c.rows = c.phase_rows();
        c.stretches = c.stretches();
        c.verdict_ms = c.you.approach_ms.zip(c.ghost.approach_ms).map(|(a, b)| a - b);
        c.verdict = match (c.you.approach_ms, c.ghost.approach_ms) {
            (Some(a), Some(b)) => {
                let d = a - b;
                let when = format!("({a:.0} ms against {b:.0} ms from go to 200 uu from the ball)");
                if d.abs() < 0.5 {
                    format!("Dead even: both get to the ball at the same time {when}.")
                } else if d > 0.0 {
                    format!("The ghost gets to the ball {d:.0} ms sooner {when}.")
                } else {
                    format!("You get to the ball {:.0} ms sooner than the ghost {when}.", -d)
                }
            }
            (None, Some(_)) => "You don't reach the ball; the ghost does.".into(),
            (Some(_), None) => "The ghost doesn't reach the ball; you do.".into(),
            (None, None) => "Neither car reaches the ball.".into(),
        };
        c.biggest = match c.stretches.iter().max_by(|a, b| a.lost_ms.abs().total_cmp(&b.lost_ms.abs())) {
            Some(s) if s.lost_ms.abs() >= 1.0 => {
                let total = c.verdict_ms.unwrap_or(0.0);
                let share = if total.abs() >= 1.0 { format!(" of the {total:.0}") } else { String::new() };
                if s.lost_ms > 0.0 {
                    let mut t = format!("Most of it goes {}: you lose {:.0} ms{share} there.", s.name, s.lost_ms);
                    if s.name.starts_with("after landing") {
                        t += &c.after_landing_why();
                    }
                    t
                } else {
                    format!("You gain most {}: {:.0} ms{share}.", s.name, -s.lost_ms)
                }
            }
            _ => "Neither car gains much anywhere.".into(),
        };
        c
    }

    /// Why time goes after the landing, where nobody flips: the line the
    /// flip left the car on (a turn back to the ball), the speed it carries
    /// to the ball, and the boost pads on the way.
    fn after_landing_why(&self) -> String {
        let (a, b) = (&self.you, &self.ghost);
        let land_off = |r: &Run| r.metrics.landing.as_ref().and_then(|l| r.off_line.get(r.frame_of(l.tick)).copied()).unwrap_or(0.0);
        let mut why = Vec::new();
        let (oa, ob) = (land_off(a), land_off(b));
        if oa.abs() > ob.abs() + 50.0 {
            why.push(format!("your flip lands you {:.0} uu off the straight line to the ball (the ghost {:.0}), so you turn back to it", oa.abs(), ob.abs()));
        }
        if let (Some(x), Some(y)) = (a.metrics.contact, b.metrics.contact)
            && y.speed > x.speed + 10.0
        {
            why.push(format!("you reach it at {:.0} uu/s against {:.0}", x.speed, y.speed));
        }
        if b.pads > a.pads {
            why.push(format!("the ghost picks up {} boost {} on the way, you {}", b.pads, if b.pads == 1 { "pad" } else { "pads" }, a.pads));
        }
        if why.is_empty() {
            return String::new();
        }
        let mut t = why.join("; ");
        t[..1].make_ascii_uppercase();
        format!(" {t}.")
    }

    fn phase_rows(&self) -> Vec<Row> {
        let (a, b) = (&self.you.metrics, &self.ghost.metrics);
        let mut rows = Vec::new();
        let ms = |t: u32| t as f32 * TICK_MS;
        rows.push(Row {
            phase: "first jump",
            you: opt(a.first_jump, |t| format!("tick {t} ({:.0} ms)", ms(t))),
            ghost: opt(b.first_jump, |t| format!("tick {t} ({:.0} ms)", ms(t))),
            diff: match (a.first_jump, b.first_jump) {
                (Some(x), Some(y)) => tick_diff(x.into(), y.into(), "later", "earlier"),
                _ => "-".into(),
            },
        });
        let (da, db) = (a.dodge, b.dodge);
        rows.push(Row {
            phase: "jump -> dodge",
            you: opt(da, |d| ticks(d.delay)),
            ghost: opt(db, |d| ticks(d.delay)),
            diff: match (da, db) {
                (Some(x), Some(y)) => tick_diff(x.delay.into(), y.delay.into(), "longer", "shorter"),
                _ => "-".into(),
            },
        });
        let dir = |d: super::metrics::Dodge| {
            format!("stick {} + air roll {} = {}", side(d.stick_angle_deg), roll_name(d.roll), side(d.angle_deg))
        };
        rows.push(Row {
            phase: "dodge direction",
            you: opt(da, dir),
            ghost: opt(db, dir),
            diff: match (da, db) {
                (Some(x), Some(y)) => {
                    let d = x.angle_deg.abs() - y.angle_deg.abs();
                    if d.abs() < 1.0 {
                        "same".into()
                    } else {
                        format!("you {:.0}° {} to the side", d.abs(), if d > 0.0 { "more" } else { "less" })
                    }
                }
                _ => "-".into(),
            },
        });
        let (ca, cb) = (a.cancel, b.cancel);
        let cancel = |c: super::metrics::Cancel| format!("{} after the dodge, {:.2} strong, held {}", ticks(c.ticks), c.mean_strength, c.hold);
        rows.push(Row {
            phase: "cancel",
            you: opt(ca, cancel),
            ghost: opt(cb, cancel),
            diff: match (ca, cb) {
                (Some(x), Some(y)) => {
                    let mut s = tick_diff(x.ticks.into(), y.ticks.into(), "later", "sooner");
                    let k = x.mean_strength - y.mean_strength;
                    if k.abs() >= 0.05 {
                        s += &format!(", {} ({:+.2})", if k > 0.0 { "harder" } else { "softer" }, k);
                    }
                    s
                }
                (None, Some(_)) => "you don't cancel".into(),
                _ => "-".into(),
            },
        });
        let (ra, rb) = (a.air_roll, b.air_roll);
        let roll = |r: super::metrics::AirRoll| {
            format!("{} from {:+} to {:+} ({} ticks)", if r.dir < 0 { "left" } else { "right" }, r.press, r.release, r.release - r.press)
        };
        rows.push(Row {
            phase: "air roll (ticks from the dodge)",
            you: opt(ra, roll),
            ghost: opt(rb, roll),
            diff: match (ra, rb) {
                (Some(x), Some(y)) => {
                    let mut s = tick_diff((x.release - x.press).into(), (y.release - y.press).into(), "longer", "shorter");
                    if x.press != y.press {
                        s += &format!(", pressed {} ticks {}", (x.press - y.press).abs(), if x.press > y.press { "later" } else { "earlier" });
                    }
                    s
                }
                _ => "-".into(),
            },
        });
        let (la, lb) = (a.landing.as_ref(), b.landing.as_ref());
        let land = |l: &super::metrics::Landing| format!("tick {} ({:.0} ms), {:.0}° off flat", l.tick, ms(l.tick), l.angle_deg);
        rows.push(Row {
            phase: "landing",
            you: opt(la, land),
            ghost: opt(lb, land),
            diff: match (la, lb) {
                (Some(x), Some(y)) => {
                    let mut s = tick_diff(x.tick.into(), y.tick.into(), "later", "sooner");
                    let k = x.angle_deg - y.angle_deg;
                    if k.abs() >= 1.0 {
                        s += &format!(", {:.0}° {} flat", k.abs(), if k > 0.0 { "less" } else { "more" });
                    }
                    s
                }
                _ => "-".into(),
            },
        });
        let land_speed = |r: &Run| r.metrics.landing.as_ref().and_then(|l| r.speed.get(r.frame_of(l.tick)).copied());
        let (sa, sb) = (land_speed(&self.you), land_speed(&self.ghost));
        rows.push(Row {
            phase: "speed out of the flip (landing)",
            you: opt(sa, |v| format!("{v:.0} uu/s")),
            ghost: opt(sb, |v| format!("{v:.0} uu/s")),
            diff: match (sa, sb) {
                (Some(x), Some(y)) => format!("{:+.0} uu/s", x - y),
                _ => "-".into(),
            },
        });
        let line = |r: &Run| {
            r.metrics.landing.as_ref().and_then(|l| r.off_line.get(r.frame_of(l.tick)).copied())
        };
        let (oa, ob) = (line(&self.you), line(&self.ghost));
        let off = |v: f32| if v.abs() < 1.0 { "on it".to_string() } else { format!("{:.0} uu {}", v.abs(), if v > 0.0 { "left" } else { "right" }) };
        rows.push(Row {
            phase: "off the line to the ball (landing)",
            you: opt(oa, off),
            ghost: opt(ob, off),
            diff: match (oa, ob) {
                (Some(x), Some(y)) if (x.abs() - y.abs()).abs() < 10.0 => "same".into(),
                (Some(x), Some(y)) => format!("you {:.0} uu {} off it", (x.abs() - y.abs()).abs(), if x.abs() > y.abs() { "further" } else { "less far" }),
                _ => "-".into(),
            },
        });
        rows.push(Row {
            phase: "boost pads picked up",
            you: self.you.pads.to_string(),
            ghost: self.ghost.pads.to_string(),
            diff: tick_diff_n(self.you.pads.into(), self.ghost.pads.into()),
        });
        let (ka, kb) = (a.contact, b.contact);
        rows.push(Row {
            phase: "time to ball",
            you: opt(self.you.approach_ms, |t| format!("{t:.1} ms (touch tick {})", ka.map_or(0, |c| c.tick))),
            ghost: opt(self.ghost.approach_ms, |t| format!("{t:.1} ms (touch tick {})", kb.map_or(0, |c| c.tick))),
            diff: match (self.you.approach_ms, self.ghost.approach_ms) {
                (Some(x), Some(y)) if (x - y).abs() < 0.5 => "same".into(),
                (Some(x), Some(y)) => format!("you {:.1} ms {}", (x - y).abs(), if x > y { "later" } else { "sooner" }),
                _ => "-".into(),
            },
        });
        rows.push(Row {
            phase: "speed at the touch",
            you: opt(ka, |c| format!("{:.0} uu/s", c.speed)),
            ghost: opt(kb, |c| format!("{:.0} uu/s", c.speed)),
            diff: match (ka, kb) {
                (Some(x), Some(y)) => format!("{:+.0} uu/s", x.speed - y.speed),
                _ => "-".into(),
            },
        });
        rows
    }

    /// The ghost's frame for your frame `k` (fractional), and whether it's
    /// past either end of the ghost.
    fn ghost_pos(&self, k: f64) -> f64 {
        self.align.ghost_pos(k, self.ghost.progress.len())
    }

    /// Your time behind the ghost at your frame `k`, in ticks.
    fn behind_ticks(&self, k: usize) -> Option<f32> {
        let p = *self.you.progress.get(k)?;
        let g = &self.ghost.progress;
        // The first ghost frame at least as far, interpolated.
        let i = g.iter().position(|&q| q >= p)?;
        let at = if i == 0 { 0.0 } else { (i - 1) as f32 + (p - g[i - 1]) / (g[i] - g[i - 1]).max(1e-6) };
        // That ghost frame is shown at your frame `at - offset`.
        Some(k as f32 - (at - self.align.offset as f32))
    }

    /// The gap at your (fractional) frame `pos`.
    pub fn gap(&self, pos: f64) -> Gap {
        let k = (pos.max(0.0) as usize).min(self.you.progress.len().saturating_sub(1));
        let g = self.ghost_pos(pos) as usize;
        let at = |v: &[f32], i: usize| v.get(i.min(v.len().saturating_sub(1))).copied().unwrap_or(0.0);
        Gap {
            along_uu: at(&self.ghost.progress, g) - at(&self.you.progress, k),
            behind_ms: self.behind_ticks(k).map(|t| t * TICK_MS),
            you_speed: at(&self.you.speed, k),
            ghost_speed: at(&self.ghost.speed, g),
        }
    }

    /// Before the first touch of either car (after it, progress toward the
    /// ball's go position stops meaning anything).
    pub fn before_touch(&self, pos: f64) -> bool {
        let you = self.you.touch_frame().map_or(f64::INFINITY, |f| f as f64);
        let ghost = self.ghost.touch_frame().map_or(f64::INFINITY, |f| self.align.main_frame(f) as f64);
        pos <= you.min(ghost)
    }

    /// Time lost over each stretch of your attempt, between your markers.
    fn stretches(&self) -> Vec<Stretch> {
        let m = &self.you.metrics;
        let r = &self.you;
        let mut cuts: Vec<(&'static str, usize)> = vec![("before your jump", r.go)];
        if let Some(j) = m.first_jump {
            cuts.push(("in the first jump (jump to dodge)", r.frame_of(j)));
        }
        if let Some(d) = m.dodge {
            cuts.push(("in the air (dodge to landing)", r.frame_of(d.tick)));
        }
        if let Some(l) = &m.landing {
            cuts.push(("after landing (landing to the ball)", r.frame_of(l.tick)));
        }
        let Some(end) = r.approach_ms.map(|t| r.go + (t / TICK_MS).floor() as usize) else { return Vec::new() };
        let total = self.verdict_ms;
        let mut out = Vec::new();
        for (i, &(name, from)) in cuts.iter().enumerate() {
            let to = cuts.get(i + 1).map_or(end, |c| c.1).min(end);
            if to <= from {
                continue;
            }
            let at = |k: usize| if k == r.go { Some(0.0) } else { self.behind_ticks(k).map(|t| t * TICK_MS) };
            // The last stretch ends at the finish: the verdict itself.
            let end_ms = if to == end { total.or_else(|| at(to)) } else { at(to) };
            if let (Some(a), Some(b)) = (at(from), end_ms) {
                out.push(Stretch { name, from, to, lost_ms: b - a });
            }
        }
        out
    }

    /// The whole comparison as plain text (the panel's content, for the
    /// command line and the docs).
    pub fn report(&self) -> String {
        let mut s = format!("you: {}   ghost: {}\n", self.you.name, self.ghost.name);
        for r in &self.rows {
            s += &format!("  {:31} you {:48} ghost {:48} {}\n", r.phase, r.you, r.ghost, r.diff);
        }
        s += "time behind the ghost, by stretch of your attempt:\n";
        for st in &self.stretches {
            s += &format!("  {:38} {:+6.1} ms (frames {}..{})\n", st.name, st.lost_ms, st.from, st.to);
        }
        s += &format!("{}\n{}\n", self.verdict, self.biggest);
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kickoff::Spawn;
    use crate::labs::speedflip::{
        ideal::coached,
        rlrec::params_recording,
        script::{Side, SpeedflipParams},
        sim::{attempt, init_rocketsim, kickoff_arena, user_controls},
    };
    use crate::input::InputMap;

    fn map() -> Option<InputMap> {
        if !init_rocketsim() {
            eprintln!("skipping: no collision meshes");
            return None;
        }
        Some(InputMap::scripted(user_controls()))
    }

    /// The same flip against itself: no differences anywhere.
    #[test]
    fn identical_runs_compare_even() {
        let Some(map) = map() else { return };
        let rec = params_recording(Spawn::Center, &coached(Spawn::Center, Side::Left), &map);
        let c = Comparison::new(&rec, "a", &rec, "b", Alignment::default());
        assert_eq!(c.verdict_ms, Some(0.0));
        assert!(c.verdict.starts_with("Dead even"), "{}", c.verdict);
        for r in &c.rows[..6] {
            assert_eq!(r.diff, "same", "{r:?}");
        }
        for k in [0.0, 100.0, 250.0] {
            let g = c.gap(k);
            assert_eq!(g.along_uu, 0.0);
            assert!(g.behind_ms.unwrap().abs() < 1e-3, "{g:?}");
        }
        assert!(c.stretches.iter().all(|s| s.lost_ms.abs() < 1e-3));
    }

    /// A flip that jumps 6 ticks late against the coached one: the metrics
    /// match the lab's, the rows say so, and the time lost adds up to the
    /// verdict.
    #[test]
    fn late_jump_is_found() {
        let Some(map) = map() else { return };
        let good = coached(Spawn::Center, Side::Left);
        let late = SpeedflipParams { jump_tick: good.jump_tick + 6, ..good };
        let (a, b) = (params_recording(Spawn::Center, &late, &map), params_recording(Spawn::Center, &good, &map));
        let c = Comparison::new(&a, "late", &b, "coached", Alignment::default());
        assert_eq!(c.rows[0].diff, "you 6 ticks later");
        assert_eq!(c.rows[1].diff, "same");
        // The lab's own run of the same flip.
        let (arena, car) = kickoff_arena(Spawn::Center, &user_controls());
        let lab = approach_ticks(&attempt(&arena, car, &good, &map)).unwrap() * TICK_MS;
        assert!((c.ghost.approach_ms.unwrap() - lab).abs() < 0.01, "{:?} vs {lab}", c.ghost.approach_ms);
        let total = c.verdict_ms.unwrap();
        assert!(total > 0.0, "{}", c.report());
        let sum: f32 = c.stretches.iter().map(|s| s.lost_ms).sum();
        assert!((sum - total).abs() < 0.5, "{sum} vs {total}\n{}", c.report());
        // Ahead of you on the way in.
        let mid = c.you.frame_of(c.you.metrics.landing.as_ref().unwrap().tick) as f64;
        assert!(c.gap(mid).along_uu > 0.0 && c.before_touch(mid));
        // A left flip from the centre spawn (blue's left is +x) drifts left.
        let k = mid as usize;
        assert!(c.you.off_line[k] > 0.0 && a.frames[k].car.pos[0] > 0.0, "{}", c.you.off_line[k]);
    }
}
