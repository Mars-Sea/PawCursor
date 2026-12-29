//! What the user chose, kept between runs in a small text file.

use std::{env, fs, io, path::PathBuf};

pub const SMALLEST: u32 = 40;
pub const LARGEST: u32 = 300;
pub const SLOWEST: u32 = 40;
pub const FASTEST: u32 = 200;

/// The pet there is before anybody chose one.
pub const PET: &str = "black";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// In percent.
    pub size: u32,
    /// Follow speed multiplier in percent (`40..=200`, `100` = standard).
    pub speed: u32,
    /// The id of a pet that may be gone by now.
    pub pet: String,
    /// Whether the cat takes the arrow's place or runs after it.
    pub replace: bool,
    pub sound: bool,
    pub yarn: bool,
    pub swipe_to_nest: bool,
    /// Pause pet mode automatically while watching fullscreen video or playing fullscreen games.
    pub hide_on_fullscreen: bool,
    /// Play the startup peek-and-walk intro animation when launching the app.
    pub startup_animation: bool,
    /// Saved custom cat-bed position within the active display, stored as permille `(0..=1000, 0..=1000)`.
    pub nest_pos: Option<(u16, u16)>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            size: 100,
            speed: 100,
            pet: PET.into(),
            replace: true,
            sound: false,
            yarn: false,
            swipe_to_nest: false,
            hide_on_fullscreen: true,
            startup_animation: true,
            nest_pos: None,
        }
    }
}

pub fn size_from(text: &str) -> Option<u32> {
    text.parse().ok().filter(|size| (SMALLEST..=LARGEST).contains(size))
}

pub fn speed_from(text: &str) -> Option<u32> {
    text.parse().ok().filter(|speed| (SLOWEST..=FASTEST).contains(speed))
}

fn nest_pos_from(text: &str) -> Option<(u16, u16)> {
    let (x, y) = text.split_once(',')?;
    let parse_unit = |part: &str| {
        let v: f32 = part.trim().parse().ok()?;
        (v.is_finite() && (0.0..=1.0).contains(&v)).then(|| (v * 1000.0).round().clamp(0.0, 1000.0) as u16)
    };
    Some((parse_unit(x)?, parse_unit(y)?))
}

/// Where the app keeps what the user has.
pub fn folder() -> Option<PathBuf> {
    if cfg!(windows) {
        Some(PathBuf::from(env::var_os("APPDATA")?).join("Cat Cursor"))
    } else if cfg!(target_os = "macos") {
        Some(PathBuf::from(env::var_os("HOME")?).join("Library/Application Support/Cat Cursor"))
    } else {
        let base = env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(".local/share")))?;
        Some(base.join("pawcursor"))
    }
}

fn path() -> Option<PathBuf> {
    Some(folder()?.join("settings.txt"))
}

impl Settings {
    pub fn load() -> Self {
        path().and_then(|path| fs::read_to_string(path).ok()).map_or_else(Self::default, |text| Self::parse(&text))
    }

    pub fn save(&self) -> io::Result<()> {
        let path = path().ok_or(io::ErrorKind::NotFound)?;
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(path, self.text())
    }

    /// Whatever it cannot read stays as it is by default.
    fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            match (key.trim(), value.trim()) {
                ("size", value) => settings.size = size_from(value).unwrap_or(settings.size),
                ("speed", value) => settings.speed = speed_from(value).unwrap_or(settings.speed),
                ("cat", value) if !value.is_empty() => settings.pet = value.into(),
                ("yarn", value) => settings.yarn = value.parse().unwrap_or(settings.yarn),
                ("sound", value) => settings.sound = value.parse().unwrap_or(settings.sound),
                ("swipe_to_nest", value) => settings.swipe_to_nest = value.parse().unwrap_or(settings.swipe_to_nest),
                ("hide_on_fullscreen", value) => {
                    settings.hide_on_fullscreen = value.parse().unwrap_or(settings.hide_on_fullscreen)
                }
                ("startup_animation", value) => {
                    settings.startup_animation = value.parse().unwrap_or(settings.startup_animation)
                }
                ("replace", value) => settings.replace = value.parse().unwrap_or(settings.replace),
                ("nest_pos", value) => settings.nest_pos = nest_pos_from(value).or(settings.nest_pos),
                _ => {}
            }
        }
        settings
    }

    fn text(&self) -> String {
        let mut out = format!(
            "size={}\nspeed={}\ncat={}\nreplace={}\nsound={}\nswipe_to_nest={}\nyarn={}\nhide_on_fullscreen={}\nstartup_animation={}\n",
            self.size,
            self.speed,
            self.pet,
            self.replace,
            self.sound,
            self.swipe_to_nest,
            self.yarn,
            self.hide_on_fullscreen,
            self.startup_animation
        );
        if let Some((x, y)) = self.nest_pos {
            out.push_str(&format!("nest_pos={:.3},{:.3}\n", f32::from(x) / 1000.0, f32::from(y) / 1000.0));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_wrote() {
        let settings = Settings {
            size: 160,
            speed: 80,
            pet: "小 虎".into(),
            replace: false,
            sound: true,
            yarn: true,
            swipe_to_nest: true,
            hide_on_fullscreen: false,
            startup_animation: false,
            nest_pos: Some((150, 825)),
        };
        assert_eq!(Settings::parse(&settings.text()), settings);
    }

    #[test]
    fn a_broken_file_does_no_harm() {
        assert_eq!(Settings::parse("size=9000\ncat=\nreplace\nnest_pos=2.0,-1\n\u{0}"), Settings::default());
        assert_eq!(Settings::parse("size = 80\r\nwhat=1\r\n"), Settings { size: 80, ..Default::default() });
    }
}
