use gpui_kit::{
    App, Global, Window,
    component::{Theme, ThemeMode},
};
use std::{fs, io::Write, path::PathBuf};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shortcut {
    #[default]
    AltQ,
    CtrlAltQ,
    AltShiftQ,
}
impl Shortcut {
    pub const ALL: [Self; 3] = [Self::AltQ, Self::CtrlAltQ, Self::AltShiftQ];
    pub fn label(self) -> &'static str {
        match self {
            Self::AltQ => "Alt+Q",
            Self::CtrlAltQ => "Ctrl+Alt+Q",
            Self::AltShiftQ => "Alt+Shift+Q",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Target {
    #[default]
    Auto,
    English,
    Russian,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preferences {
    pub shortcut: Shortcut,
    pub appearance: Appearance,
    pub target: Target,
    pub copy_only: bool,
    pub auto_check_updates: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            shortcut: Shortcut::default(),
            appearance: Appearance::default(),
            target: Target::default(),
            copy_only: false,
            auto_check_updates: true,
        }
    }
}
impl Global for Preferences {}
/// Writable per-user directory; survives uninstall and is never shared with the install dir.
pub fn dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("COMMADOCK_CONFIG_DIR") {
        return PathBuf::from(dir);
    }
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("CommaDock")
}
pub fn path() -> PathBuf {
    dir().join("preferences-v1.txt")
}
impl Preferences {
    fn parse(s: &str) -> Self {
        let mut p = Self::default();
        for line in s.lines() {
            if let Some((key, value)) = line.split_once('=') {
                match (key, value) {
                    ("shortcut", "ctrl-alt-q") => p.shortcut = Shortcut::CtrlAltQ,
                    ("shortcut", "alt-shift-q") => p.shortcut = Shortcut::AltShiftQ,
                    ("appearance", "light") => p.appearance = Appearance::Light,
                    ("appearance", "dark") => p.appearance = Appearance::Dark,
                    ("target", "en") => p.target = Target::English,
                    ("target", "ru") => p.target = Target::Russian,
                    ("copy_only", "true") => p.copy_only = true,
                    ("auto_check_updates", "false") => p.auto_check_updates = false,
                    _ => {}
                }
            }
        }
        p
    }
    fn encode(self) -> String {
        format!(
            "shortcut={}\nappearance={}\ntarget={}\ncopy_only={}\nauto_check_updates={}\n",
            match self.shortcut {
                Shortcut::AltQ => "alt-q",
                Shortcut::CtrlAltQ => "ctrl-alt-q",
                Shortcut::AltShiftQ => "alt-shift-q",
            },
            match self.appearance {
                Appearance::System => "system",
                Appearance::Light => "light",
                Appearance::Dark => "dark",
            },
            match self.target {
                Target::Auto => "auto",
                Target::English => "en",
                Target::Russian => "ru",
            },
            self.copy_only,
            self.auto_check_updates
        )
    }
    pub fn load() -> Self {
        let f = path();
        if fs::metadata(&f).is_ok_and(|m| m.len() <= 4096) {
            fs::read_to_string(f)
                .map(|s| Self::parse(&s))
                .unwrap_or_default()
        } else {
            Self::default()
        }
    }
    pub fn save(self) -> anyhow::Result<()> {
        let f = path();
        let dir = f
            .parent()
            .ok_or_else(|| anyhow::anyhow!("No preferences directory"))?;
        fs::create_dir_all(dir)?;
        let tmp = dir.join(format!("preferences-{}.tmp", std::process::id()));
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp)?;
        let result = (|| -> anyhow::Result<()> {
            file.write_all(self.encode().as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp, &f)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
}
pub fn apply(p: Preferences, w: &mut Window, cx: &mut App) {
    match p.appearance {
        Appearance::System => Theme::sync_system_appearance(Some(w), cx),
        Appearance::Light => Theme::change(ThemeMode::Light, Some(w), cx),
        Appearance::Dark => Theme::change(ThemeMode::Dark, Some(w), cx),
    }
    crate::appearance::apply(cx);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let p = Preferences {
            shortcut: Shortcut::CtrlAltQ,
            appearance: Appearance::Dark,
            target: Target::Russian,
            copy_only: true,
            auto_check_updates: false,
        };
        assert_eq!(Preferences::parse(&p.encode()), p)
    }
    #[test]
    fn invalid_falls_back() {
        assert_eq!(
            Preferences::parse("shortcut=invalid\nunknown=value"),
            Preferences::default()
        )
    }
}
