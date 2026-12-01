//! `settings.json`: player preferences. Not part of the simulation and never
//! recorded; the mouse sensitivity is applied before input is recorded.

use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Multiplies mouse movement. 1.0 is the default.
    pub sensitivity: f32,
}

pub const STEP: f32 = 0.25;
pub const MIN: f32 = 0.25;
pub const MAX: f32 = 4.0;

impl Default for Settings {
    fn default() -> Self {
        Settings { sensitivity: 1.0 }
    }
}

impl Settings {
    pub fn to_json(&self) -> String {
        format!("{{\n  \"mouse_sensitivity\": {}\n}}\n", self.sensitivity)
    }

    /// shortcut: reads only the keys it knows by scanning the text, so it
    /// ignores structure; use a JSON crate when settings grow past a few numbers.
    pub fn from_json(text: &str) -> Settings {
        let mut s = Settings::default();
        if let Some(i) = text.find("\"mouse_sensitivity\"") {
            let rest = text[i..].split_once(':').map_or("", |p| p.1).trim_start();
            let num: String = rest
                .chars()
                .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-'))
                .collect();
            if let Ok(v) = num.parse::<f32>() {
                s.sensitivity = v.clamp(MIN, MAX);
            }
        }
        s
    }

    /// A missing or unreadable file gives the defaults.
    pub fn load(path: &Path) -> Settings {
        std::fs::read_to_string(path)
            .map_or_else(|_| Settings::default(), |t| Settings::from_json(&t))
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        std::fs::write(path, self.to_json()).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// One step up or down, kept on the grid.
    pub fn nudge(&mut self, up: bool) {
        let v = self.sensitivity + if up { STEP } else { -STEP };
        self.sensitivity = ((v / STEP).round() * STEP).clamp(MIN, MAX);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trips_and_bad_input_gives_defaults() {
        let s = Settings { sensitivity: 2.5 };
        assert_eq!(Settings::from_json(&s.to_json()), s);
        assert_eq!(Settings::from_json("nonsense"), Settings::default());
        assert_eq!(
            Settings::from_json("{\"mouse_sensitivity\": 99}").sensitivity,
            MAX
        );
    }
}
