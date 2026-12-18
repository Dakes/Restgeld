//! User settings, stored as TOML in the config directory (app-shell: Settings persistence).

use std::{
    io::Write as _,
    path::{Path, PathBuf},
};

use restgeld_core::Currency;
use serde::{Deserialize, Serialize};

use crate::{analysis::ForecastPrefs, i18n::Language, theme::ThemeId};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecorationsMode {
    /// Follow the desktop: draw our own bar only when it declines server-side decorations.
    #[default]
    Auto,
    Show,
    Hide,
}

/// Everything the user can change in the settings screen.
/// `None` means "not chosen yet": resolved from the system on first start, then saved.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: Option<Language>,
    pub theme: Option<ThemeId>,
    pub decorations: DecorationsMode,
    /// The app's currency (currency: Currency setting); files without it had the euro.
    pub currency: Currency,
    pub forecast: ForecastPrefs,
    /// Fetch every connection with a remembered PIN after start (bank-sync: Fetch at start).
    pub fetch_at_start: bool,
    /// Bars of the flicker code (bank-connection: Flicker code).
    pub flicker: FlickerPrefs,
}

/// Width and speed of the flicker code's bars, as the user set them for their TAN generator.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FlickerPrefs {
    /// Width of the five bars together, in logical pixels.
    pub width: u32,
    /// Frames a second.
    pub speed: u32,
}

impl FlickerPrefs {
    pub const WIDTHS: std::ops::RangeInclusive<u32> = 200..=520;
    pub const WIDTH_STEP: u32 = 20;
    pub const SPEEDS: std::ops::RangeInclusive<u32> = 6..=40;
    pub const SPEED_STEP: u32 = 2;

    /// Values out of range, from an edited file, are moved into it.
    pub fn clamped(self) -> Self {
        Self {
            width: self.width.clamp(*Self::WIDTHS.start(), *Self::WIDTHS.end()),
            speed: self.speed.clamp(*Self::SPEEDS.start(), *Self::SPEEDS.end()),
        }
    }
}

impl Default for FlickerPrefs {
    fn default() -> Self {
        Self { width: 300, speed: 16 }
    }
}

/// Settings with every invalid value left out (it takes its default), and whether there was one.
/// `Err` when the text is no TOML at all.
fn parse_lenient(text: &str) -> Result<(Settings, bool), toml::de::Error> {
    let mut table: toml::Table = toml::from_str(text)?;
    let mut dropped = false;
    if let Some(toml::Value::Table(forecast)) = table.get("forecast") {
        let (kept, d) = valid_entries::<ForecastPrefs>(forecast);
        dropped |= d;
        table.insert("forecast".into(), toml::Value::Table(kept));
    }
    if let Some(toml::Value::Table(flicker)) = table.get("flicker") {
        let (kept, d) = valid_entries::<FlickerPrefs>(flicker);
        dropped |= d;
        table.insert("flicker".into(), toml::Value::Table(kept));
    }
    let (kept, d) = valid_entries::<Settings>(&table);
    Ok((toml::Value::Table(kept).try_into()?, dropped || d))
}

/// The entries of `table` that `T` accepts one by one (all its fields have defaults).
fn valid_entries<T: serde::de::DeserializeOwned>(table: &toml::Table) -> (toml::Table, bool) {
    let mut kept = toml::Table::new();
    let mut dropped = false;
    for (key, value) in table {
        let alone: toml::Table = std::iter::once((key.clone(), value.clone())).collect();
        if toml::Value::Table(alone).try_into::<T>().is_ok() {
            kept.insert(key.clone(), value.clone());
        } else {
            dropped = true;
        }
    }
    (kept, dropped)
}

/// What [`SettingsFile::load_checked`] found.
#[derive(Debug, Default)]
pub struct Loaded {
    pub settings: Settings,
    /// Where an unusable settings file was moved; the user should be told.
    pub set_aside: Option<PathBuf>,
}

/// Loads and saves [`Settings`] at a fixed path.
#[derive(Debug, Clone)]
pub struct SettingsFile {
    path: PathBuf,
}

impl SettingsFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// A missing file gives defaults. An invalid value falls back to its default and the other
    /// values stay; then, and when the file is unreadable or no TOML at all, the file is renamed to
    /// `<name>.invalid` first, so the app still starts and the next save cannot destroy it.
    pub fn load_checked(&self) -> Loaded {
        let (settings, problem) = match std::fs::read_to_string(&self.path) {
            Ok(text) => match parse_lenient(&text) {
                Ok((settings, false)) => return Loaded { settings, set_aside: None },
                Ok((settings, true)) => (settings, "invalid values".to_owned()),
                Err(e) => (Settings::default(), e.to_string()),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Loaded::default(),
            Err(e) => (Settings::default(), e.to_string()),
        };
        let mut aside = self.path.clone().into_os_string();
        aside.push(".invalid");
        let aside = PathBuf::from(aside);
        log::warn!("settings file {} is unusable ({problem}); moving it to {}", self.path.display(), aside.display());
        if let Err(e) = std::fs::rename(&self.path, &aside) {
            log::error!("cannot move {} aside: {e}", self.path.display());
        }
        Loaded { settings, set_aside: Some(aside) }
    }

    /// [`Self::load_checked`] without the report.
    pub fn load(&self) -> Settings {
        self.load_checked().settings
    }

    /// Writes atomically: a temporary file in the same directory, then rename.
    pub fn save(&self, settings: &Settings) -> std::io::Result<()> {
        let dir = self.path.parent().unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(dir)?;
        let text = toml::to_string_pretty(settings).map_err(std::io::Error::other)?;
        let tmp = dir.join(format!(".{}.tmp", self.path.file_name().and_then(|n| n.to_str()).unwrap_or("settings")));
        {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(text.as_bytes())?;
            f.sync_all()?;
        }
        std::fs::rename(&tmp, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let file = SettingsFile::new(dir.path().join("sub/settings.toml"));
        let s = Settings {
            language: Some(Language::En),
            theme: Some(ThemeId::CtpMocha),
            decorations: DecorationsMode::Hide,
            currency: Currency::from_code("CHF").unwrap(),
            forecast: ForecastPrefs { buffer_cents: 150_000, horizon_months: 24, ..ForecastPrefs::default() },
            fetch_at_start: true,
            flicker: FlickerPrefs { width: 360, speed: 20 },
        };
        file.save(&s).unwrap();
        assert!(std::fs::read_to_string(file.path()).unwrap().contains("currency = \"CHF\""));
        assert_eq!(file.load(), s);
        assert!(!dir.path().join("sub/.settings.toml.tmp").exists());
    }

    // currency: Currency setting / Settings file without a currency; an unknown code is invalid
    #[test]
    fn currency_defaults_to_the_euro_and_unknown_codes_are_invalid() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "language = \"de\"\n").unwrap();
        let loaded = SettingsFile::new(&path).load_checked();
        assert_eq!((loaded.settings.currency, loaded.set_aside), (Currency::EUR, None));

        std::fs::write(&path, "language = \"de\"\ncurrency = \"XAU\"\n").unwrap();
        let loaded = SettingsFile::new(&path).load_checked();
        assert_eq!(loaded.settings.currency, Currency::EUR);
        assert_eq!(loaded.settings.language, Some(Language::De), "the other values stay");
        assert!(loaded.set_aside.is_some());
    }

    // bank-sync: Fetch at start / Default; a settings file of 0.1.0 has none of the bank keys.
    #[test]
    fn old_settings_file_without_the_key_loads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "language = \"de\"\ncurrency = \"EUR\"\n[forecast]\nbuffer_cents = 100000\n").unwrap();
        let loaded = SettingsFile::new(&path).load_checked();
        assert_eq!(loaded.set_aside, None);
        assert!(!loaded.settings.fetch_at_start, "off by default");
        assert_eq!(loaded.settings.flicker, FlickerPrefs::default());

        std::fs::write(&path, "fetch_at_start = true\n[flicker]\nwidth = 380\nspeed = \"fast\"\n").unwrap();
        let loaded = SettingsFile::new(&path).load_checked();
        assert!(loaded.settings.fetch_at_start);
        assert_eq!(loaded.settings.flicker, FlickerPrefs { width: 380, ..FlickerPrefs::default() });
        assert!(loaded.set_aside.is_some(), "the invalid speed is reported");
        assert_eq!(FlickerPrefs { width: 5, speed: 900 }.clamped(), FlickerPrefs { width: 200, speed: 40 });
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(SettingsFile::new(dir.path().join("none.toml")).load(), Settings::default());
    }

    #[test]
    fn corrupt_file_gives_defaults_and_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "language = [[[ nonsense").unwrap();
        let file = SettingsFile::new(&path);
        let loaded = file.load_checked();
        assert_eq!(loaded.settings, Settings::default());
        let aside = dir.path().join("settings.toml.invalid");
        assert_eq!(loaded.set_aside.as_deref(), Some(aside.as_path()));
        file.save(&loaded.settings).unwrap();
        assert_eq!(std::fs::read_to_string(aside).unwrap(), "language = [[[ nonsense");
    }

    #[test]
    fn unknown_values_give_defaults_for_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(
            &path,
            "theme = \"neon\"\nlanguage = \"en\"\n[forecast]\nbuffer_cents = 250000\nhorizon_months = \"x\"\n",
        )
        .unwrap();
        let loaded = SettingsFile::new(path).load_checked();
        // Only the invalid values take their defaults.
        let expected = Settings {
            language: Some(Language::En),
            forecast: ForecastPrefs { buffer_cents: 250_000, ..ForecastPrefs::default() },
            ..Settings::default()
        };
        assert_eq!(loaded.settings, expected);
        assert!(loaded.set_aside.is_some());
    }
}
