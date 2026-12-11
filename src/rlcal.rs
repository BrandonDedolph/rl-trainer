//! Reading RLCal's per-physics-tick recordings (`<test>.phys.csv`, written by
//! calibration/plugin), scripted or `manual` (the player driving).
//!
//! Each row is the car and ball as `Car_TA.SetVehicleInput` saw them, before
//! that tick's physics, plus the input the game used that tick (after its
//! stick and trigger deadzones, before quantization and sensitivity). The
//! sensitivities and dodge deadzone the game used are in the matching frame
//! log's `# input` header (`<test>.csv`).

use std::collections::HashMap;
use std::path::Path;

use crate::input::{DodgeInput, TickInput, quantize};
use rocketsim_rs::sim::CarControls;

pub struct Recording {
    pub name: String,
    /// Rows from the first recorded "go" tick on: RLCal's first row is read
    /// on the tick it starts the run (before it applies start velocities, with
    /// no input), so it's dropped, as physcmp does.
    pub rows: Vec<HashMap<String, f32>>,
    pub steer_sens: f32,
    pub air_sens: f32,
    pub dodge_deadzone: f32,
}

impl Recording {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut lines = text.lines().filter(|l| !l.starts_with('#'));
        let header: Vec<&str> = lines.next().unwrap_or_default().split(',').collect();
        let rows: Vec<HashMap<String, f32>> = lines
            .filter(|l| !l.is_empty())
            .map(|l| {
                header
                    .iter()
                    .zip(l.split(','))
                    .map(|(h, v)| ((*h).to_owned(), v.trim().parse::<f32>().unwrap_or(f32::NAN)))
                    .collect()
            })
            .skip(1)
            .collect();
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        let name = file.trim_end_matches(".phys.csv").to_owned();
        let frames = path.with_file_name(format!("{name}.csv"));
        let header = std::fs::read_to_string(&frames).map_err(|e| format!("{}: {e}", frames.display()))?;
        let line = header.lines().find(|l| l.starts_with("# input")).ok_or("no '# input' line in the frame log")?;
        let setting = |key: &str| -> Result<f32, String> {
            line.split_whitespace()
                .find_map(|kv| kv.strip_prefix(key)?.strip_prefix('=')?.parse().ok())
                .ok_or(format!("no {key} in the frame log's '# input' line"))
        };
        Ok(Self {
            name,
            rows,
            steer_sens: setting("steering_sensitivity")?,
            air_sens: setting("air_sensitivity")?,
            dodge_deadzone: setting("dodge_threshold_pri")?,
        })
    }

    /// The input of row `i` as the trainer hands it to RocketSim before the
    /// dodge substitution: quantized and scaled like live play, plus RL's dodge
    /// stick.
    pub fn input(&self, i: usize) -> TickInput {
        let r = &self.rows[i];
        let sens = |v: f32, s: f32| (quantize(v) * s).clamp(-1.0, 1.0);
        TickInput {
            controls: CarControls {
                throttle: quantize(r["throttle"]),
                steer: sens(r["steer"], self.steer_sens),
                pitch: sens(r["pitch"], self.air_sens),
                yaw: sens(r["yaw"], self.air_sens),
                roll: sens(r["roll"], self.air_sens),
                jump: r["jump"] != 0.0,
                boost: r["boost"] != 0.0,
                handbrake: r["handbrake"] != 0.0,
            },
            dodge: DodgeInput {
                forward: quantize(r["dodge_fwd"]),
                right: quantize(r["dodge_strafe"]),
                roll: quantize(r["roll"]),
            },
        }
    }

    /// The car touched the ball during the tick that led to row `i`.
    pub fn touched(&self, i: usize) -> bool {
        let r = &self.rows[i];
        r.get("hit_n").is_some_and(|v| *v > 0.0) || r.get("touch_n").is_some_and(|v| *v > 0.0)
    }
}

/// The rigid body's axes (forward, right, up) from its quaternion, in RL's
/// frame (the convention physcmp checks: yaw 90° faces +y).
pub fn axes_from_quat(x: f32, y: f32, z: f32, w: f32) -> [[f32; 3]; 3] {
    let rot = |v: [f32; 3]| {
        // v' = v + 2w(q x v) + 2 q x (q x v)
        let q = [x, y, z];
        let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let t = cross(q, v).map(|c| 2.0 * c);
        let u = cross(q, t);
        [v[0] + w * t[0] + u[0], v[1] + w * t[1] + u[1], v[2] + w * t[2] + u[2]]
    };
    [rot([1.0, 0.0, 0.0]), rot([0.0, 1.0, 0.0]), rot([0.0, 0.0, 1.0])]
}

/// A test from an RLCal script (`calibration/tests/tests.rlcal`), parsed with
/// the plugin's grammar (calibration/plugin/src/RLCal.cpp `parse_tests`), so
/// a test can be run in RocketSim before it's recorded (`rlcal_sim`).
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptTest {
    pub name: String,
    pub car: ScriptBody,
    pub ball: ScriptBody,
    /// Seconds the plugin holds car and ball still before "go".
    pub settle: f32,
    pub segments: Vec<ScriptSeg>,
    /// `input` overrides (steering_sensitivity, air_sensitivity, dodge_threshold, deadzone).
    pub input: Vec<(String, f32)>,
    /// `boost N`: tracked from N (0-100); `None`: refilled every tick.
    pub boost: Option<f32>,
    pub flag_jumped: bool,
    pub flag_double_jumped: bool,
    pub car2: Option<ScriptBody>,
    /// `car2input`: only throttle, steer, boost and handbrake are used.
    pub car2_input: ScriptSeg,
}

/// Start state: position (uu), rotation (pitch, yaw, roll in degrees, as the
/// plugin's `rot`), velocity (uu/s) and angular velocity (rad/s).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ScriptBody {
    pub pos: [f32; 3],
    pub rot: [f32; 3],
    pub vel: [f32; 3],
    pub angvel: [f32; 3],
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ScriptSeg {
    /// Seconds of game time (`seg 0.5`), or ticks (`seg 12t`).
    pub duration: f32,
    pub ticks: Option<u32>,
    pub setboost: Option<f32>,
    pub throttle: f32,
    pub steer: f32,
    pub pitch: f32,
    pub yaw: f32,
    pub roll: f32,
    pub boost: bool,
    pub jump: bool,
    pub handbrake: bool,
    /// `aim X Y Z` (a point) or `aim ball` (`aim_ball`), with `gain`.
    pub aim: Option<[f32; 3]>,
    pub aim_ball: bool,
    pub aim_gain: f32,
    pub manual: bool,
    /// `until ...`: the segment also ends, before its length runs out, on the
    /// first tick that starts with the condition true.
    pub until: Option<Until>,
}

/// A segment's early end condition (`seg 200t ... until <cond>`), checked
/// from the state at the start of each tick, before that tick's input.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Until {
    /// `until onground`: the car is on the ground (3+ wheels on a surface).
    OnGround,
    /// `until ballbelow Z`: the ball's centre is below z = Z and falling.
    BallBelow(f32),
    /// `until balldist D`: the ball's centre is within D uu of the car's origin.
    BallDist(f32),
}

impl Until {
    /// Whether the condition holds for a car on the ground or not, at `car`,
    /// with the ball at `ball` moving with vertical speed `ball_vz`.
    pub fn holds(&self, on_ground: bool, car: [f32; 3], ball: [f32; 3], ball_vz: f32) -> bool {
        match *self {
            Until::OnGround => on_ground,
            Until::BallBelow(z) => ball[2] < z && ball_vz < 0.0,
            Until::BallDist(d) => {
                let e = [ball[0] - car[0], ball[1] - car[1], ball[2] - car[2]];
                (e[0] * e[0] + e[1] * e[1] + e[2] * e[2]).sqrt() < d
            }
        }
    }
}

impl ScriptSeg {
    /// Physics ticks the segment lasts at 120 Hz (a time-based one in game can
    /// end a tick early or late; see the script header).
    pub fn tick_count(&self) -> u32 {
        self.ticks.unwrap_or_else(|| (self.duration * 120.0).round() as u32)
    }
}

/// RL's soccar kickoff spawns for blue (x, y, yaw), as the plugin's table.
const KICKOFF_SPAWNS: [(&str, f32, f32, f32); 5] = [
    ("diag_right", -2048.0, -2560.0, 45.0),
    ("diag_left", 2048.0, -2560.0, 135.0),
    ("offcenter_right", -256.0, -3840.0, 90.0),
    ("offcenter_left", 256.0, -3840.0, 90.0),
    ("center", 0.0, -4608.0, 90.0),
];

/// Parse an RLCal script. Errors name the line, like the plugin's.
pub fn parse_script(text: &str) -> Result<Vec<ScriptTest>, String> {
    let mut tests: Vec<ScriptTest> = Vec::new();
    let mut open = false;
    for (i, raw) in text.lines().enumerate() {
        let fail = |m: &str| format!("line {}: {m}", i + 1);
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut words = line.split_whitespace();
        let kw = words.next().unwrap_or_default();
        let rest: Vec<&str> = words.collect();
        if kw == "test" {
            let name = rest.first().ok_or_else(|| fail("test needs a name"))?;
            tests.push(ScriptTest {
                name: (*name).to_owned(),
                car: ScriptBody { pos: [0.0, 0.0, 17.0], ..Default::default() },
                ball: ScriptBody { pos: [3800.0, 4900.0, 93.0], ..Default::default() },
                settle: 1.5,
                segments: Vec::new(),
                input: Vec::new(),
                boost: None,
                flag_jumped: false,
                flag_double_jumped: false,
                car2: None,
                car2_input: ScriptSeg::default(),
            });
            open = true;
            continue;
        }
        let Some(t) = tests.last_mut().filter(|_| open) else {
            return Err(fail(&format!("'{kw}' outside a test")));
        };
        let num = |s: Option<&&str>| -> Result<f32, String> {
            s.and_then(|v| v.parse::<f32>().ok()).ok_or_else(|| fail(&format!("bad number in '{line}'")))
        };
        match kw {
            "end" => open = false,
            "car" | "ball" | "car2" => {
                let b = parse_body(&rest).ok_or_else(|| fail(&format!("bad {kw} line")))?;
                match kw {
                    "car" => t.car = b,
                    "ball" => t.ball = b,
                    _ => t.car2 = Some(b),
                }
            }
            "settle" => t.settle = num(rest.first())?,
            "ballcam" | "camera" | "repeat" => {}
            "input" => {
                for kv in rest.chunks(2) {
                    t.input.push((kv[0].to_owned(), num(kv.get(1))?));
                }
            }
            "kickoff" => {
                let n = rest.first().copied().unwrap_or("");
                let &(_, x, y, yaw) = KICKOFF_SPAWNS
                    .iter()
                    .find(|k| k.0 == n)
                    .ok_or_else(|| fail(&format!("unknown kickoff spawn '{n}'")))?;
                t.car = ScriptBody { pos: [x, y, 17.0], rot: [0.0, yaw, 0.0], ..Default::default() };
                t.ball = ScriptBody { pos: [0.0, 0.0, 93.15], ..Default::default() };
                t.boost = Some(100.0 / 3.0);
                t.settle = 3.0;
            }
            "boost" => t.boost = Some(num(rest.first())?),
            "carflags" => {
                for f in &rest {
                    match *f {
                        "jumped" => t.flag_jumped = true,
                        "doublejumped" => t.flag_double_jumped = true,
                        _ => return Err(fail(&format!("unknown car flag '{f}'"))),
                    }
                }
            }
            "seg" | "car2input" => {
                let mut s = ScriptSeg { aim_gain: 3.0, ..Default::default() };
                let mut it = rest.iter().peekable();
                if kw == "seg" {
                    let d = it.next().ok_or_else(|| fail("seg needs a duration"))?;
                    if let Some(n) = d.strip_suffix('t') {
                        s.ticks = Some(n.parse().ok().filter(|n| *n >= 1).ok_or_else(|| fail("bad tick count"))?);
                    } else {
                        s.duration = d.parse().map_err(|_| fail(&format!("bad duration '{d}'")))?;
                    }
                }
                while let Some(k) = it.next() {
                    match *k {
                        "throttle" => s.throttle = num(it.next())?,
                        "steer" => s.steer = num(it.next())?,
                        "pitch" => s.pitch = num(it.next())?,
                        "yaw" => s.yaw = num(it.next())?,
                        "roll" => s.roll = num(it.next())?,
                        "gain" => s.aim_gain = num(it.next())?,
                        "setboost" => s.setboost = Some(num(it.next())?),
                        "boost" => s.boost = true,
                        "jump" => s.jump = true,
                        "handbrake" => s.handbrake = true,
                        "manual" => s.manual = true,
                        "ballcam" => {
                            it.next();
                        }
                        "until" => {
                            s.until = Some(match it.next().copied() {
                                Some("onground") => Until::OnGround,
                                Some("ballbelow") => Until::BallBelow(num(it.next())?),
                                Some("balldist") => Until::BallDist(num(it.next())?),
                                _ => return Err(fail("until onground | ballbelow Z | balldist D")),
                            });
                        }
                        "aim" => {
                            if it.peek() == Some(&&"ball") {
                                it.next();
                                s.aim_ball = true;
                            } else {
                                s.aim = Some([num(it.next())?, num(it.next())?, num(it.next())?]);
                            }
                        }
                        _ => return Err(fail(&format!("unknown seg key '{k}'"))),
                    }
                }
                if kw == "seg" {
                    t.segments.push(s);
                } else {
                    t.car2_input = s;
                }
            }
            _ => return Err(fail(&format!("unknown keyword '{kw}'"))),
        }
    }
    if open {
        return Err(format!("missing 'end' for test {}", tests.last().map_or("", |t| t.name.as_str())));
    }
    Ok(tests)
}

fn parse_body(words: &[&str]) -> Option<ScriptBody> {
    let mut it = words.iter();
    let three = |it: &mut std::slice::Iter<&str>| -> Option<[f32; 3]> {
        Some([it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?])
    };
    let mut b = ScriptBody { pos: three(&mut it)?, ..Default::default() };
    while let Some(k) = it.next() {
        match *k {
            "rot" => b.rot = three(&mut it)?,
            "vel" => b.vel = three(&mut it)?,
            "angvel" => b.angvel = three(&mut it)?,
            _ => return None,
        }
    }
    Some(b)
}

/// The car's axes (forward, right, up) for a script rotation in degrees, as
/// the plugin sets it: each angle rounded to Unreal units (65536 per turn),
/// then Unreal's FRotationMatrix (the plugin's `rot_axes`).
pub fn axes_from_rot_deg(rot: [f32; 3]) -> [[f32; 3]; 3] {
    let unr = |d: f32| ((d * 65536.0 / 360.0).round() * 360.0 / 65536.0).to_radians();
    let (p, y, r) = (unr(rot[0]), unr(rot[1]), unr(rot[2]));
    let (sp, cp, sy, cy, sr, cr) = (p.sin(), p.cos(), y.sin(), y.cos(), r.sin(), r.cos());
    [
        [cp * cy, cp * sy, sp],
        [sr * sp * cy - cr * sy, sr * sp * sy + cr * cy, -sr * cp],
        [-(cr * sp * cy + sr * sy), cy * sr - cr * sp * sy, cr * cp],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quaternion_axes() {
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let [f, r, u] = axes_from_quat(0.0, 0.0, h, h);
        assert!((f[1] - 1.0).abs() < 1e-6 && (r[0] + 1.0).abs() < 1e-6 && (u[2] - 1.0).abs() < 1e-6);
    }

    /// A tiny recording in RLCal's format round-trips.
    #[test]
    fn load_minimal() {
        let dir = std::env::temp_dir().join(format!("rlcal-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("t.csv"),
            "# test=t\n# input steering_sensitivity=1.35 air_sensitivity=1.35 dodge_threshold_pri=0.4 deadzones=x\nframe\n",
        )
        .unwrap();
        let cols = "tick,throttle,steer,pitch,yaw,roll,dodge_fwd,dodge_strafe,jump,boost,handbrake,hit_n,touch_n";
        std::fs::write(
            dir.join("t.phys.csv"),
            format!("# test=t\n{cols}\n0,0,0,0,0,0,0,0,0,0,0,0,0\n1,1,0.5,-1,0.5,0,1,0.5,1,1,0,0,0\n2,1,0,0,0,0,0,0,0,1,0,1,0\n"),
        )
        .unwrap();
        let rec = Recording::load(&dir.join("t.phys.csv")).unwrap();
        assert_eq!((rec.name.as_str(), rec.rows.len()), ("t", 2));
        assert_eq!((rec.steer_sens, rec.dodge_deadzone), (1.35, 0.4));
        let t = rec.input(0);
        assert!(t.controls.jump && t.controls.boost && t.controls.pitch == -1.0);
        assert_eq!(t.controls.steer, (quantize(0.5) * 1.35).min(1.0));
        assert_eq!(t.dodge.forward, 1.0);
        assert!(!rec.touched(0) && rec.touched(1));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn script_parses_like_the_plugin() {
        let text = "# comment\ntest a\n  car 0 -8.75 400 rot 0 90 180 vel 0 0 700 # trailing\n  carflags jumped doublejumped\n  ball 0 0 700 vel 0 0 -300\n  boost 50\n  seg 50t\n  seg 0.5 jump pitch -1 setboost 20 aim ball gain 2\n  car2 0 -1000 17 rot 0 0 0\n  car2input throttle 1 boost\nend\ntest b\n  kickoff center\n  seg 1t\nend\n";
        let t = parse_script(text).unwrap();
        assert_eq!(t.len(), 2);
        let a = &t[0];
        assert_eq!(a.car.pos, [0.0, -8.75, 400.0]);
        assert_eq!(a.car.rot, [0.0, 90.0, 180.0]);
        assert_eq!(a.ball.vel, [0.0, 0.0, -300.0]);
        assert!(a.flag_jumped && a.flag_double_jumped);
        assert_eq!(a.boost, Some(50.0));
        assert_eq!(a.segments[0].tick_count(), 50);
        let s = &a.segments[1];
        assert!(s.jump && s.aim_ball && s.pitch == -1.0 && s.aim_gain == 2.0 && s.setboost == Some(20.0));
        assert_eq!(s.tick_count(), 60);
        assert!(a.car2.is_some() && a.car2_input.boost && a.car2_input.throttle == 1.0);
        assert_eq!((t[1].car.pos[1], t[1].settle, t[1].ball.pos[2]), (-4608.0, 3.0, 93.15));
        assert!(parse_script("test x\n  seg 1 wobble\nend\n").unwrap_err().contains("line 2"));
        let u = parse_script("test u\n  seg 200t jump until ballbelow 300\n  seg 9t until onground\n  seg 5t until balldist 250.5\nend\n").unwrap();
        let until: Vec<_> = u[0].segments.iter().map(|s| s.until).collect();
        assert_eq!(until, [Some(Until::BallBelow(300.0)), Some(Until::OnGround), Some(Until::BallDist(250.5))]);
        assert!(Until::BallBelow(300.0).holds(false, [0.0; 3], [0.0, 0.0, 299.0], -1.0));
        assert!(!Until::BallBelow(300.0).holds(false, [0.0; 3], [0.0, 0.0, 299.0], 1.0), "rising");
        assert!(Until::BallDist(10.0).holds(false, [1.0, 1.0, 1.0], [5.0, 5.0, 5.0], 0.0));
        assert!(parse_script("test x\n  seg 1 until wobble\nend\n").is_err());
        assert!(parse_script("test x\n").is_err());
    }

    /// The whole checked-in script parses.
    #[test]
    fn tests_rlcal_parses() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/calibration/tests/tests.rlcal")).unwrap();
        let tests = parse_script(&text).unwrap();
        assert!(tests.len() > 100);
    }

    #[test]
    fn script_rotation_axes() {
        // Yaw 90 faces +y with its right at -x (as the quaternion convention
        // above); roll 180 turns it upside down, right at +x.
        let [f, r, u] = axes_from_rot_deg([0.0, 90.0, 180.0]);
        assert!((f[1] - 1.0).abs() < 1e-6 && (r[0] - 1.0).abs() < 1e-6 && (u[2] + 1.0).abs() < 1e-6);
        let [_, r, _] = axes_from_rot_deg([0.0, 90.0, 0.0]);
        assert!((r[0] + 1.0).abs() < 1e-6);
        let [f, _, _] = axes_from_rot_deg([30.0, 0.0, 0.0]);
        assert!((f[2] - 0.5).abs() < 1e-4, "positive pitch is nose up");
    }
}
