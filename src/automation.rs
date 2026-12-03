use crate::model::{Config, Levels, Rule};
use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Trigger {
    pub enabled: bool,
    pub delay: u32,
    pub level: u8,
    pub target: String,
    pub profile: String,
}
impl Default for Trigger {
    fn default() -> Self {
        Self {
            enabled: false,
            delay: 5,
            level: 25,
            target: String::new(),
            profile: String::new(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub language: String,
    pub key_target: String,
    pub order: Vec<String>,
    pub city: String,
    pub latitude: f64,
    pub longitude: f64,
    pub fade: u16,
    pub idle: Trigger,
    pub lock: Trigger,
    pub repository: String,
    pub background_updates: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            language: "system".into(),
            key_target: String::new(),
            order: vec![],
            city: String::new(),
            latitude: 0.,
            longitude: 0.,
            fade: 0,
            idle: Trigger::default(),
            lock: Trigger {
                delay: 0,
                level: 15,
                ..Default::default()
            },
            repository: String::new(),
            background_updates: false,
        }
    }
}
impl Options {
    pub fn validate(&self) -> Result<(), String> {
        if !["system", "ru", "en"].contains(&self.language.as_str())
            || !(-90.0..=90.0).contains(&self.latitude)
            || !(-180.0..=180.0).contains(&self.longitude)
            || self.fade > 600
            || self.idle.delay == 0
            || [&self.idle, &self.lock]
                .iter()
                .any(|t| t.level > 100 || t.delay > 1440)
        {
            return Err("Проверьте параметры правила / Invalid settings".into());
        }
        if !self.repository.is_empty() {
            let parts: Vec<_> = self.repository.split('/').collect();
            if parts.len() != 2
                || parts.iter().any(|s| {
                    s.is_empty()
                        || *s == "."
                        || *s == ".."
                        || s.len() > 100
                        || !s
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
                })
            {
                return Err("GitHub: owner/repository".into());
            }
        }
        Ok(())
    }
    pub fn trigger(&self, idle_seconds: u64, locked: Option<u64>) -> Option<(&str, &Trigger)> {
        if let Some(seconds) = locked {
            if self.lock.enabled && seconds >= u64::from(self.lock.delay) * 60 {
                return Some(("lock", &self.lock));
            }
        }
        if self.idle.enabled && idle_seconds >= u64::from(self.idle.delay) * 60 {
            return Some(("idle", &self.idle));
        }
        None
    }
}
impl Config {
    // NOAA fractional-year approximation. No event is emitted during polar day/night.
    fn occurrence(&self, day: NaiveDate, r: &Rule) -> Option<NaiveDateTime> {
        if !r.enabled
            || r.days & (1 << day.weekday().num_days_from_monday()) == 0
            || !self.profiles.iter().any(|p| p.id == r.profile)
        {
            return None;
        }
        let midnight = day.and_hms_opt(0, 0, 0)?;
        if r.sun.is_empty() {
            return (r.minute < 1440).then(|| midnight + Duration::minutes(r.minute.into()));
        }
        if self.options.city.trim().is_empty() {
            return None;
        }
        let g = std::f64::consts::TAU * (day.ordinal0() as f64)
            / if day.leap_year() { 366. } else { 365. };
        let eq = 229.18
            * (0.000075 + 0.001868 * g.cos()
                - 0.032077 * g.sin()
                - 0.014615 * (2. * g).cos()
                - 0.040849 * (2. * g).sin());
        let dec = 0.006918 - 0.399912 * g.cos() + 0.070257 * g.sin() - 0.006758 * (2. * g).cos()
            + 0.000907 * (2. * g).sin()
            - 0.002697 * (3. * g).cos()
            + 0.00148 * (3. * g).sin();
        let lat = self.options.latitude.to_radians();
        let cos_h = 90.833_f64.to_radians().cos() / (lat.cos() * dec.cos()) - lat.tan() * dec.tan();
        if cos_h.abs() > 1. {
            return None;
        }
        let h = cos_h.acos().to_degrees() * if r.sun == "sunset" { -1. } else { 1. };
        let utc = midnight
            + Duration::minutes((720. - 4. * (self.options.longitude + h) - eq).round() as i64);
        Some(
            Utc.from_utc_datetime(&utc)
                .with_timezone(&Local)
                .naive_local()
                + Duration::minutes(r.offset.into()),
        )
    }
    pub fn scheduled(&self, now: NaiveDateTime, next: bool) -> Option<(NaiveDateTime, &Rule)> {
        if !self.schedule {
            return None;
        }
        let mut best: Option<(NaiveDateTime, &Rule)> = None;
        for delta in if next { -2..=9 } else { -9..=2 } {
            let day = now.date() + Duration::days(delta);
            for r in &self.rules {
                if let Some(t) = self.occurrence(day, r) {
                    if (t > now) == next
                        && best.is_none_or(|(old, _)| if next { t < old } else { t > old })
                    {
                        best = Some((t, r))
                    }
                }
            }
        }
        best
    }
}
pub fn interpolate(from: &Levels, to: &Levels, fraction: f64) -> Levels {
    to.iter()
        .map(|(id, &end)| {
            let a = f64::from(*from.get(id).unwrap_or(&end));
            (
                id.clone(),
                (a + (f64::from(end) - a) * fraction.clamp(0., 1.)).round() as u8,
            )
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lock_overrides_idle_only_after_delay() {
        let mut o = Options::default();
        o.idle.enabled = true;
        o.lock.enabled = true;
        o.lock.delay = 1;
        assert!(o.trigger(299, None).is_none());
        assert_eq!(o.trigger(360, Some(59)).unwrap().0, "idle");
        assert_eq!(o.trigger(360, Some(60)).unwrap().0, "lock");
        assert!(o.trigger(0, None).is_none());
    }
    #[test]
    fn polar_and_equinox() {
        let mut c = Config::default();
        c.options.city = "Test".into();
        c.profiles.push(crate::model::Profile {
            id: "p".into(),
            name: "p".into(),
            levels: Levels::new(),
        });
        let mut r = Rule {
            id: "r".into(),
            profile: "p".into(),
            minute: 0,
            enabled: true,
            days: 127,
            sun: "sunrise".into(),
            offset: 0,
        };
        let d = NaiveDate::from_ymd_opt(2026, 3, 20).unwrap();
        let rise = c.occurrence(d, &r).unwrap();
        r.sun = "sunset".into();
        assert!((710..740).contains(&(c.occurrence(d, &r).unwrap() - rise).num_minutes()));
        c.options.latitude = 89.;
        assert!(
            c.occurrence(NaiveDate::from_ymd_opt(2026, 6, 21).unwrap(), &r)
                .is_none()
        );
    }
}
