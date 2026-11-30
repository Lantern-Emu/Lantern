//! Records which git commit this binary was built from, so the source-install updater
//! (src/update.rs) can tell whether GitHub has anything newer.

use std::process::Command;

fn main() {
    let commit = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    println!("cargo:rustc-env=LANTERN_GIT_COMMIT={commit}");
    // Rebuild (so the recorded commit stays right) whenever HEAD moves.
    for p in [".git/HEAD", ".git/refs/heads", ".git/packed-refs"] {
        println!("cargo:rerun-if-changed={p}");
    }
}
