//! Milestone 6, desktop export: the exported folder runs with an empty
//! environment, reads Python only from inside itself, and plays exactly like
//! the development build.

#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::process::Command;

const EXE: &str = env!("CARGO_BIN_EXE_platformer");

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sage-export-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn run(cmd: &mut Command) -> String {
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn an_exported_game_is_self_contained_and_plays_the_same() {
    let out = scratch("game");
    run(Command::new(EXE).args(["export", "--out"]).arg(&out));
    // Refuses to overwrite.
    assert!(
        !Command::new(EXE)
            .args(["export", "--out"])
            .arg(&out)
            .status()
            .unwrap()
            .success()
    );

    let launcher = out.join("platformer.sh");
    // No PATH, no PYTHON* variables: nothing but the folder.
    let paths = run(Command::new(&launcher).env_clear().arg("paths"));
    let prefix = out.to_string_lossy().into_owned();
    assert!(paths.lines().count() >= 2);
    for line in paths.lines() {
        assert!(line.starts_with(&prefix), "{line} is outside the export");
    }
    assert!(out.join("assets/jump.wav").is_file());

    let exported = run(Command::new(&launcher).env_clear().arg("headless"));
    let dev = run(Command::new(EXE).arg("headless"));
    assert_eq!(exported, dev, "the export plays differently");
    let _ = std::fs::remove_dir_all(&out);
}
