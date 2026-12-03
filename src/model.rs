#[cfg(test)]
use chrono::Duration;
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

pub type Levels = BTreeMap<String, u8>;
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Preference {
    pub name: String,
    pub min: u8,
    pub max: u8,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub levels: Levels,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rule {
    pub id: String,
    pub profile: String,
    pub minute: u16,
    #[serde(default)]
    pub sun: String,
    #[serde(default)]
    pub offset: i16,
    pub days: u8,
    pub enabled: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub options: crate::automation::Options,
    #[serde(default)]
    pub restore: Levels,
    pub last_update: i64,
    pub theme: String,
    pub step: u8,
    pub schedule: bool,
    pub hotkeys: bool,
    pub up: String,
    pub down: String,
    pub toggle: String,
    pub startup: bool,
    pub devices: BTreeMap<String, Preference>,
    pub profiles: Vec<Profile>,
    pub rules: Vec<Rule>,
    pub shades: Levels,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            options: Default::default(),
            restore: Levels::new(),
            last_update: 0,
            theme: "system".into(),
            step: 5,
            schedule: false,
            hotkeys: true,
            up: "Ctrl+Alt+ArrowUp".into(),
            down: "Ctrl+Alt+ArrowDown".into(),
            toggle: "Ctrl+Alt+KeyL".into(),
            startup: false,
            devices: Default::default(),
            profiles: vec![],
            rules: vec![],
            shades: Default::default(),
        }
    }
}
pub fn directory() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("LumaBrightness")
}
impl Config {
    pub fn load(path: &Path) -> Result<Self, String> {
        match fs::read(path) {
            Ok(data) => {
                serde_json::from_slice(&data).map_err(|e| format!("Ошибка в настройках: {e}"))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.to_string()),
        }
    }
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let parent = path.parent().ok_or("Недоступна папка настроек")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let mut f = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        serde_json::to_writer_pretty(f.as_file_mut(), self).map_err(|e| e.to_string())?;
        f.as_file().sync_all().map_err(|e| e.to_string())?;
        f.persist(path).map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn limits(&self, id: &str, soft: bool) -> (u8, u8) {
        let floor = if soft { 10 } else { 0 };
        self.devices
            .get(id)
            .map(|p| {
                let min = p.min.clamp(floor, 99);
                (min, p.max.clamp(min + 1, 100))
            })
            .unwrap_or((floor, 100))
    }
    // Choose the latest local wall-clock occurrence, including the previous week.
    // The occurrence key lets a manual adjustment last until the next event.
    pub fn current_rule(&self, now: NaiveDateTime) -> Option<(NaiveDateTime, &Rule)> {
        self.scheduled(now, false)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catch_up_after_sleep_and_across_week() {
        let mut c = Config::default();
        c.schedule = true;
        c.profiles.push(Profile {
            id: "p".into(),
            name: "p".into(),
            levels: Levels::new(),
        });
        c.rules.push(Rule {
            id: "mon".into(),
            profile: "p".into(),
            minute: 8 * 60,
            sun: String::new(),
            offset: 0,
            days: 1,
            enabled: true,
        });
        let now = chrono::NaiveDate::from_ymd_opt(2026, 12, 7)
            .unwrap()
            .and_hms_opt(7, 59, 0)
            .unwrap();
        assert_eq!(
            c.current_rule(now).unwrap().0.date(),
            now.date() - Duration::days(7)
        );
        assert_eq!(
            c.current_rule(now + Duration::minutes(1)).unwrap().0,
            now + Duration::minutes(1)
        );
        c.schedule = false;
        assert!(c.current_rule(now).is_none());
    }
}
