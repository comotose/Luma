use crate::model::{Config, Profile, Rule};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    os::windows::process::CommandExt,
    process::Command,
};
#[derive(Clone, Serialize, Deserialize)]
pub struct Bundle {
    pub version: u8,
    pub monitors: BTreeMap<String, String>,
    pub profiles: Vec<Profile>,
    pub rules: Vec<Rule>,
    pub up: String,
    pub down: String,
    pub toggle: String,
    pub hotkeys: bool,
    pub city: String,
    pub latitude: f64,
    pub longitude: f64,
}
impl Bundle {
    pub fn from_config(c: &Config, mut monitors: BTreeMap<String, String>) -> Self {
        for id in c.profiles.iter().flat_map(|p| p.levels.keys()) {
            monitors.entry(id.clone()).or_insert_with(|| {
                c.devices
                    .get(id)
                    .map(|p| p.name.clone())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| id.clone())
            });
        }
        Self {
            version: 1,
            monitors,
            profiles: c.profiles.clone(),
            rules: c.rules.clone(),
            up: c.up.clone(),
            down: c.down.clone(),
            toggle: c.toggle.clone(),
            hotkeys: c.hotkeys,
            city: c.options.city.clone(),
            latitude: c.options.latitude,
            longitude: c.options.longitude,
        }
    }
    pub fn save(&self, en: bool) -> Result<(), String> {
        let Some(path) = rfd::FileDialog::new()
            .set_title(if en {
                "Export Luma settings"
            } else {
                "Экспорт настроек Luma"
            })
            .add_filter("JSON", &["json"])
            .set_file_name("Luma.json")
            .save_file()
        else {
            return Ok(());
        };
        let mut f = tempfile::NamedTempFile::new_in(path.parent().ok_or("Invalid folder")?)
            .map_err(|e| e.to_string())?;
        serde_json::to_writer_pretty(f.as_file_mut(), self).map_err(|e| e.to_string())?;
        f.persist(path).map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn open() -> Result<Option<Self>, String> {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Luma JSON", &["json"])
            .pick_file()
        else {
            return Ok(None);
        };
        let mut data = vec![];
        std::fs::File::open(path)
            .map_err(|e| e.to_string())?
            .take(1_048_577)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        if data.len() > 1_048_576 {
            return Err("File exceeds 1 MiB".into());
        }
        let b: Self = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
        let profiles: BTreeSet<_> = b.profiles.iter().map(|p| &p.id).collect();
        let rules: BTreeSet<_> = b.rules.iter().map(|r| &r.id).collect();
        if b.version != 1
            || b.monitors.len() > 128
            || b.profiles.len() > 256
            || b.rules.len() > 1024
            || profiles.len() != b.profiles.len()
            || rules.len() != b.rules.len()
            || !(-90.0..=90.0).contains(&b.latitude)
            || !(-180.0..=180.0).contains(&b.longitude)
            || b.profiles.iter().any(|p| {
                p.id.is_empty()
                    || p.name.trim().is_empty()
                    || p.name.chars().count() > 80
                    || p.levels
                        .iter()
                        .any(|(id, v)| *v > 100 || !b.monitors.contains_key(id))
            })
            || b.rules.iter().any(|r| {
                r.id.is_empty()
                    || !profiles.contains(&r.profile)
                    || r.days == 0
                    || r.days > 127
                    || r.minute >= 1440
                    || !["", "sunrise", "sunset"].contains(&r.sun.as_str())
                    || r.offset.unsigned_abs() > 720
            })
        {
            return Err("Invalid Luma backup".into());
        }
        Ok(Some(b))
    }
}
pub fn version_check(repo: &str, en: bool) -> Result<String, String> {
    if repo.is_empty() {
        return Err(if en {
            "Select a release repository first"
        } else {
            "Сначала укажите репозиторий релизов"
        }
        .into());
    }
    let exe = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .ok_or("Windows directory unavailable")?
        .join("System32/curl.exe");
    let out = Command::new(exe)
        .creation_flags(0x08000000)
        .args([
            "--disable",
            "--silent",
            "--show-error",
            "--fail",
            "--proto",
            "=https",
            "--max-filesize",
            "1048576",
            "--max-time",
            "12",
            "--user-agent",
            "Luma-Brightness",
            &format!("https://api.github.com/repos/{repo}/releases/latest"),
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(if en {
            "Could not read the latest GitHub release"
        } else {
            "Не удалось получить последний релиз GitHub"
        }
        .into());
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    let latest = semver::Version::parse(
        v["tag_name"]
            .as_str()
            .ok_or("Missing tag")?
            .trim_start_matches('v'),
    )
    .map_err(|e| e.to_string())?;
    let current = semver::Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
    Ok(if latest > current {
        format!(
            "{} {latest} · github.com/{repo}/releases",
            if en {
                "Available"
            } else {
                "Доступна версия"
            }
        )
    } else {
        format!(
            "Luma {current} · {}",
            if en {
                "Up to date"
            } else {
                "Установлена актуальная версия"
            }
        )
    })
}
