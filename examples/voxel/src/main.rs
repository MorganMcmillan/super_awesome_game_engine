//! ```text
//! voxel play     [--seed N] [--record FILE] [--new]    windowed; loads save.bin if there is one and saves
//!                                                      it on exit, on a crash, and every minute;
//!                                                      --new starts fresh; settings.json holds preferences;
//!                                                      --no-reload turns off hot reloading (see dev.rs)
//! voxel headless [--seed N] [--ticks N]                a scripted run, prints the state hash
//! voxel replay   FILE [--hashes OUT]                   replay a recording headless
//! voxel render   --out FILE [--ticks N] [--demo] [--size WxH]       a PNG (CPU); --demo lays out a pickaxe
//! voxel migrate  FILE [--out OUT]                      rewrite an older save as the current version
//!                                                      (the original is kept as FILE.vN.bak when rewriting in place)
//! voxel gen-textures [--out DIR]                       write the 16x16 PNGs drawn from the SVGs
//! ```

use sage_app::cli::{self, Args};
use sage_core::{Simulation, TickInput};
use sage_platform::WindowOptions;
use sage_platform::game_window::{GameApp, render_frame, run_game_windowed};
use voxel::{Game, bits, input_map, view::VIEW};

fn script(tick: u64) -> TickInput {
    let mut b = bits::FWD;
    let turn = if tick % 200 < 60 { 6.0 } else { 0.0 };
    if tick.is_multiple_of(90) {
        b |= bits::JUMP | bits::BREAK;
    }
    TickInput {
        buttons: bits::pack(b, turn, 0.0, 0),
    }
}

/// Starts the executable again with the same arguments (the build that
/// replaced this one), and loads the save this one just wrote.
fn relaunch() -> Result<(), String> {
    let mut cmd = std::process::Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
    cmd.args(std::env::args().skip(1).filter(|a| a != "--new"));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        Err(format!("could not restart: {}", cmd.exec()))
    }
    #[cfg(not(unix))]
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

fn run() -> Result<(), String> {
    let a = Args::from_env(
        "play",
        &[
            "--seed", "--record", "--hashes", "--out", "--ticks", "--size",
        ],
        &["--mute", "--demo", "--new", "--no-reload"],
    )?;
    let seed: u64 = a.get("--seed", 1)?;
    match a.cmd.as_str() {
        "play" => {
            let mut game = Game::new(seed)?;
            game.settings_path = Some("settings.json".into());
            game.settings = voxel::settings::Settings::load("settings.json".as_ref());
            game.save_path = Some("save.bin".into());
            let existing = std::path::Path::new("save.bin").exists();
            if existing && !a.has("--new") {
                // A save that cannot be read is set aside, not overwritten
                // when the game saves on exit.
                if let Err(e) = game.load_from_disk() {
                    eprintln!("save.bin could not be loaded ({e}); kept as save.bin.bad");
                    std::fs::rename("save.bin", "save.bin.bad").map_err(|e| e.to_string())?;
                }
            } else if existing {
                std::fs::copy("save.bin", "save.bin.old").map_err(|e| e.to_string())?;
                eprintln!("--new: the old save is kept as save.bin.old");
            }
            let mut options =
                WindowOptions::new(format!("{} voxel", sage_core::CODENAME), (1280, 720));
            options.audio = false;
            if !a.has("--no-reload") {
                game.enable_hot_reload();
            }
            // However the game ends, even by crashing, the world is saved.
            let run = voxel::run_and_save(&mut game, |g| {
                run_game_windowed(g, seed, &input_map(), &options)
            })?;
            if let Some(p) = a.value("--record") {
                cli::write_file(p, run.recording.to_text())?;
            }
            if game.restart_requested() {
                return relaunch();
            }
        }
        "headless" => {
            let mut g = Game::new(seed)?;
            for _ in 0..a.get("--ticks", 3600u64)? {
                g.step(script(g.tick()));
            }
            println!(
                "tick={} hp={} hash={:#018x}",
                g.tick(),
                g.player.hp,
                g.state_hash()
            );
        }
        "replay" => {
            let g = cli::replay(a.file.as_deref(), a.value("--hashes"), Game::new)?;
            println!("tick={} hash={:#018x}", g.tick(), g.state_hash());
        }
        "render" => {
            let out = a.value("--out").ok_or("render needs --out FILE")?;
            let mut g = Game::new(seed)?;
            if a.has("--demo") {
                g.demo_crafting();
            }
            for _ in 0..a.get("--ticks", 0u64)? {
                g.step(TickInput::EMPTY);
            }
            let size = match a.value("--size") {
                Some(t) => {
                    let (w, h) = t.split_once('x').ok_or("--size looks like 1920x1080")?;
                    [
                        w.parse().map_err(|_| "--size: bad width")?,
                        h.parse().map_err(|_| "--size: bad height")?,
                    ]
                }
                None => [VIEW[0] as u32 * 2, VIEW[1] as u32 * 2],
            };
            g.set_viewport(size);
            let img = render_frame(&g.frame(), &g.images(), size);
            cli::write_file(out, img.to_png_bytes()?)?;
            println!("{out}");
        }
        "migrate" => {
            let path = a.file.as_deref().ok_or("migrate needs a save file")?;
            let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
            let v =
                voxel::save::version(&bytes).ok_or(format!("{path} is not a voxel save file"))?;
            if v == voxel::save::CURRENT {
                println!("{path} is already version {v}");
                return Ok(());
            }
            let new = voxel::save::migrate(&bytes)?;
            let out = a.value("--out").unwrap_or(path);
            if out == path {
                let backup = format!("{path}.v{v}.bak");
                if std::path::Path::new(&backup).exists() {
                    return Err(format!("{backup} already exists; move it or use --out"));
                }
                cli::write_file(&backup, &bytes)?;
            }
            cli::write_file(out, new)?;
            println!(
                "migrated {path} (version {v}) to version {} in {out}",
                voxel::save::CURRENT
            );
        }
        "gen-textures" => {
            let dir = a.value("--out").unwrap_or("examples/voxel/assets/textures");
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            for (name, img) in voxel::art::all()? {
                cli::write_file(&format!("{dir}/{name}.png"), img.to_png_bytes()?)?;
            }
            println!("wrote {dir}");
        }
        other => return Err(format!("unknown command '{other}'")),
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    cli::exit(run())
}
