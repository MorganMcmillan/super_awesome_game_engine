//! Hot reloading, for the person playing and the person editing.
//!
//! While the game runs it watches, every few frames:
//! - `assets/svg/*.svg`: a changed texture is redrawn at 16x16 and swapped in;
//! - `assets/recipes.txt`: a changed recipe list replaces the old one (a
//!   mistake is shown in the game and the old list stays);
//! - `settings.json`: read again when it changes;
//! - the game's own executable: when `cargo build` replaces it, the game
//!   saves, closes and starts the new build, which loads the save. Rust code
//!   cannot be swapped inside a running process without a plugin loader, so
//!   this is a restart that keeps your world, not a swap.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use sage_assets::Image;

use crate::Game;
use crate::settings::Settings;
use crate::world::{parse_recipes, parse_smelting};

/// Where the assets are while developing.
pub const ASSET_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets");

/// Frames between looks at the disk.
const EVERY: u64 = 20;

#[derive(Default)]
pub struct Dev {
    dir: Option<PathBuf>,
    frame: u64,
    recipes: Option<SystemTime>,
    settings: Option<SystemTime>,
    /// The running executable and its time when the game started.
    exe: Option<(PathBuf, Option<SystemTime>)>,
    /// A newer executable seen on the last look; it must hold still for one
    /// more look before the game restarts, so a half-written file is not run.
    exe_seen: Option<SystemTime>,
    pending: Vec<(u64, Image)>,
    pub restart: bool,
}

fn stamp(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

impl Game {
    /// Starts watching `dir` (and the settings file and the executable).
    pub fn watch(&mut self, dir: &Path, exe: Option<PathBuf>) {
        self.tex.reload(dir); // notes what is there
        self.dev.dir = Some(dir.to_path_buf());
        self.dev.recipes = stamp(&dir.join("recipes.txt"));
        self.dev.settings = self.settings_path.as_deref().and_then(stamp);
        self.dev.exe = exe.map(|p| {
            let t = stamp(&p);
            (p, t)
        });
    }

    pub fn enable_hot_reload(&mut self) {
        let exe = std::env::current_exe().ok();
        self.watch(Path::new(ASSET_DIR), exe);
    }

    /// True when the game has saved and wants to be started again.
    pub fn restart_requested(&self) -> bool {
        self.dev.restart
    }

    /// Looks at the disk once and applies what changed.
    pub fn poll_dev(&mut self) {
        let Some(dir) = self.dev.dir.clone() else {
            return;
        };
        let (changed, errors) = self.tex.reload(&dir);
        for name in &changed {
            let (id, img) = (self.tex.asset_id(name), self.tex.image(name).clone());
            self.dev.pending.push((id, img));
        }
        if !changed.is_empty() {
            self.say(&format!("Reloaded textures: {}", changed.join(", ")));
        }
        if let Some(e) = errors.first() {
            self.say(e);
        }
        let path = dir.join("recipes.txt");
        let m = stamp(&path);
        if m != self.dev.recipes {
            self.dev.recipes = m;
            match std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|t| Ok((parse_recipes(&t)?, parse_smelting(&t)?)))
            {
                Ok((r, smelting)) => {
                    self.recipes = r;
                    self.smelting = smelting;
                    self.say("Reloaded recipes");
                }
                Err(e) => self.say(&e),
            }
        }
        if let Some(p) = self.settings_path.clone() {
            let m = stamp(&p);
            if m != self.dev.settings {
                self.dev.settings = m;
                if m.is_some() {
                    self.settings = Settings::load(&p);
                }
            }
        }
        if let Some((path, started)) = &self.dev.exe {
            let now = stamp(path);
            if now.is_some() && now != *started {
                if self.dev.exe_seen == now {
                    self.dev.restart = true;
                    let _ = self.save_to_disk();
                } else {
                    self.dev.exe_seen = now;
                }
            }
        }
    }

    /// Called every frame by the window.
    pub(crate) fn dev_frame(&mut self) -> bool {
        self.dev.frame += 1;
        if self.dev.frame.is_multiple_of(EVERY) {
            self.poll_dev();
        }
        self.dev.restart
    }

    pub(crate) fn dev_images(&mut self) -> Vec<(u64, Image)> {
        std::mem::take(&mut self.dev.pending)
    }
}
