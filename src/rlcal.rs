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
}
