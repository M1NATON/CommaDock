use anyhow::Context;
use gpui_kit::{
    App, Global, Window,
    component::{Theme, ThemeMode},
};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shortcut {
    #[default]
    AltQ,
    CtrlAltQ,
    AltShiftQ,
    CtrlShiftQ,
}
impl Shortcut {
    pub const ALL: [Self; 4] = [
        Self::AltQ,
        Self::CtrlAltQ,
        Self::AltShiftQ,
        Self::CtrlShiftQ,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::AltQ => "Alt+Q",
            Self::CtrlAltQ => "Ctrl+Alt+Q",
            Self::AltShiftQ => "Alt+Shift+Q",
            Self::CtrlShiftQ => "Ctrl+Shift+Q",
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
    pub preview_changes: bool,
    pub direct_keys: bool,
    pub startup_notice: bool,
    pub start_hidden: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            shortcut: Shortcut::default(),
            appearance: Appearance::default(),
            target: Target::default(),
            copy_only: false,
            auto_check_updates: true,
            preview_changes: false,
            direct_keys: false,
            startup_notice: false,
            start_hidden: true,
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
pub fn word_exceptions_path() -> PathBuf {
    dir().join("word-exceptions.txt")
}
pub fn excluded_apps_path() -> PathBuf {
    dir().join("excluded-apps.txt")
}
const MAX_LIST_BYTES: u64 = 64 * 1024;
fn read_list(path: &Path) -> anyhow::Result<Option<String>> {
    match fs::metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("Не удалось прочитать {}", path.display())),
        Ok(m) if m.len() > MAX_LIST_BYTES => anyhow::bail!("Список слишком большой"),
        Ok(_) => fs::read_to_string(path)
            .map(Some)
            .with_context(|| format!("Не удалось прочитать {}", path.display())),
    }
}
fn parse_words(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect()
}
fn parse_excluded(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| {
            let name = line.rsplit(['\\', '/']).next()?.trim().to_ascii_lowercase();
            if name.is_empty() {
                return None;
            }
            Some(if name.ends_with(".exe") {
                name
            } else {
                format!("{name}.exe")
            })
        })
        .collect()
}
/// Words that spelling must leave untouched. Unreadable list means no exceptions.
pub fn word_exceptions() -> Vec<String> {
    read_list(&word_exceptions_path())
        .ok()
        .flatten()
        .map(|text| parse_words(&text))
        .unwrap_or_default()
}
/// Executables whose selections are not processed. A read error must disable exclusions.
pub fn excluded_apps() -> anyhow::Result<Vec<String>> {
    Ok(read_list(&excluded_apps_path())?
        .map(|text| parse_excluded(&text))
        .unwrap_or_default())
}
impl Preferences {
    fn parse(s: &str) -> Self {
        let mut p = Self::default();
        for line in s.lines() {
            if let Some((key, value)) = line.split_once('=') {
                match (key, value) {
                    ("shortcut", "ctrl-alt-q") => p.shortcut = Shortcut::CtrlAltQ,
                    ("shortcut", "alt-shift-q") => p.shortcut = Shortcut::AltShiftQ,
                    ("shortcut", "ctrl-shift-q") => p.shortcut = Shortcut::CtrlShiftQ,
                    ("appearance", "light") => p.appearance = Appearance::Light,
                    ("appearance", "dark") => p.appearance = Appearance::Dark,
                    ("target", "en") => p.target = Target::English,
                    ("target", "ru") => p.target = Target::Russian,
                    ("copy_only", "true") => p.copy_only = true,
                    ("auto_check_updates", "false") => p.auto_check_updates = false,
                    ("preview_changes", "true") => p.preview_changes = true,
                    ("direct_keys", "true") => p.direct_keys = true,
                    ("startup_notice", "true") => p.startup_notice = true,
                    ("start_hidden", "false") => p.start_hidden = false,
                    _ => {}
                }
            }
        }
        p
    }
    fn encode(self) -> String {
        format!(
            "shortcut={}\nappearance={}\ntarget={}\ncopy_only={}\nauto_check_updates={}\npreview_changes={}\ndirect_keys={}\nstartup_notice={}\nstart_hidden={}\n",
            match self.shortcut {
                Shortcut::AltQ => "alt-q",
                Shortcut::CtrlAltQ => "ctrl-alt-q",
                Shortcut::AltShiftQ => "alt-shift-q",
                Shortcut::CtrlShiftQ => "ctrl-shift-q",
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
            self.auto_check_updates,
            self.preview_changes,
            self.direct_keys,
            self.startup_notice,
            self.start_hidden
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
            preview_changes: true,
            direct_keys: true,
            startup_notice: true,
            start_hidden: false,
        };
        for shortcut in Shortcut::ALL {
            let prefs = Preferences { shortcut, ..p };
            assert_eq!(Preferences::parse(&prefs.encode()), prefs);
        }
    }
    #[test]
    fn invalid_falls_back() {
        assert_eq!(
            Preferences::parse("shortcut=invalid\nunknown=value"),
            Preferences::default()
        )
    }
    #[test]
    fn new_defaults() {
        let p = Preferences::default();
        assert!(p.start_hidden);
        assert!(!p.preview_changes && !p.direct_keys && !p.startup_notice);
    }
    #[test]
    fn parses_lists() {
        assert_eq!(
            parse_words("# Comment\n CommaDock \n\nProoflet\n"),
            vec!["CommaDock", "Prooflet"]
        );
        assert_eq!(
            parse_excluded("# apps\nTelegram\nC:\\Apps\\Notepad.EXE\nexplorer.exe\n"),
            vec!["telegram.exe", "notepad.exe", "explorer.exe"]
        );
    }
    #[test]
    fn missing_list_is_empty() {
        let dir = std::env::temp_dir().join(format!("commadock-list-test-{}", std::process::id()));
        let path = dir.join("missing.txt");
        assert_eq!(read_list(&path).unwrap(), None);
    }
}
