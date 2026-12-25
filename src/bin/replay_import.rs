//! Turn part of a Rocket League `.replay` into a recording for the replay view.
//!
//! - `replay_import <file.replay>`: players, the frames of their flip resets, and goals;
//! - `replay_import <file.replay> <player> <from> <to> <out.rlrec>`: one clip.
//!
//! Then: `cargo run --release -- --replay <out.rlrec>`.

use std::path::Path;

use rl_trainer::import::Replay;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let file = args.first().ok_or("usage: replay_import <file.replay> [<player> <from> <to> <out.rlrec>]")?;
    let replay = Replay::parse(&std::fs::read(file).map_err(|e| format!("reading {file}: {e}"))?)?;
    let [_, player, from, to, out] = args.as_slice() else {
        println!("{} frames", replay.frames());
        for (name, resets) in replay.players() {
            println!("{name}: {} flip resets at frames {resets:?}", resets.len());
        }
        for (frame, who) in replay.goals() {
            println!("goal at frame {frame}: {who}");
        }
        return Ok(());
    };
    let n = |s: &str| s.parse::<usize>().map_err(|e| format!("frame {s:?}: {e}"));
    let clip = replay.clip(player, n(from)?, n(to)?)?;
    clip.recording.save(Path::new(out))?;
    println!("{out}: {} ticks ({:.2} s), flip resets at ticks {:?}", clip.recording.ticks(), clip.recording.duration_s(), clip.refreshed);
    if !clip.in_step {
        println!("warning: this file samples the car and the ball on different ticks; their gap is off by several ticks");
    }
    Ok(())
}
