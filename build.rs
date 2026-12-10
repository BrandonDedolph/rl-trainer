//! Stamps the git commit into the build (`RL_TRAINER_GIT`), so recordings
//! can say which version of the trainer and its physics made them.

use std::process::Command;

fn main() {
    let commit = Command::new("git")
        .args(["describe", "--always", "--dirty", "--abbrev=12"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();
    println!("cargo:rustc-env=RL_TRAINER_GIT={commit}");
    // Re-stamp when HEAD or the index moves (in a worktree `.git` is a file,
    // so ask git where they are).
    for what in ["HEAD", "index"] {
        if let Some(p) = Command::new("git")
            .args(["rev-parse", "--git-path", what])
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
        {
            println!("cargo:rerun-if-changed={}", p.trim());
        }
    }
    println!("cargo:rerun-if-changed=src");
}
