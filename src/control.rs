use crate::{Levels, Msg, Screen, State, automation::interpolate, platform, transfer};
use chrono::Local;
use std::{collections::BTreeMap, time::Instant};
use tao::event_loop::EventLoopProxy;
pub struct Transition {
    pub from: Levels,
    pub to: Levels,
    pub start: Instant,
    pub seconds: u16,
}
impl State {
    pub fn english(&self) -> bool {
        language(&self.cfg.options.language)
    }
    pub fn snapshot(&self) -> Levels {
        self.screens
            .iter()
            .filter(|s| s.mode != "Затемнение" || self.cfg.shades.contains_key(&s.id))
            .map(|s| {
                (
                    s.id.clone(),
                    self.requested.get(&s.id).copied().unwrap_or(s.value),
                )
            })
            .collect()
    }
    pub fn manual(&mut self) {
        self.fade = None;
        self.active_profile.clear();
        if self.condition.is_some() {
            self.suppressed = true;
            self.end_condition();
        }
    }
    pub fn end_condition(&mut self) {
        self.condition = None;
        if !self.cfg.restore.is_empty() {
            self.write_levels(self.cfg.restore.clone(), crate::WriteKind::Restore);
        }
    }
    fn temporary(&mut self, key: String, values: Levels) {
        let visible = self.snapshot();
        // Include previously overridden targets so switching from idle to lock
        // can release a screen which the lock rule does not target.
        let mut next = self.cfg.restore.clone();
        for (id, v) in values {
            if let Some(&current) = visible.get(&id) {
                self.cfg.restore.entry(id.clone()).or_insert(current);
                next.insert(id, v);
            }
        }
        if let Err(e) = self.cfg.save(&self.path) {
            self.message = e;
            return;
        }
        self.condition = Some(key);
        self.fade = None;
        self.write_levels(next, crate::WriteKind::Temporary);
    }
    pub fn automation_tick(&mut self) {
        if self.scanning || self.screens.is_empty() {
            return;
        }
        let idle = if self.cfg.options.idle.enabled {
            platform::idle_seconds()
        } else {
            0
        };
        let selected = self
            .cfg
            .options
            .trigger(idle, self.locked.map(|s| s.elapsed().as_secs()))
            .map(|(k, t)| (k.to_owned(), t.clone()));
        if let Some((kind, t)) = selected {
            let key = format!("{kind}:{}:{}:{}", t.target, t.profile, t.level);
            if !self.suppressed && self.condition.as_deref() != Some(&key) {
                let values = if t.profile.is_empty() {
                    self.screens
                        .iter()
                        .map(|s| (s.id.clone(), t.level))
                        .collect()
                } else {
                    self.cfg
                        .profiles
                        .iter()
                        .find(|p| p.id == t.profile)
                        .map(|p| p.levels.clone())
                        .unwrap_or_default()
                };
                let values = values
                    .into_iter()
                    .filter(|(id, _)| t.target.is_empty() || &t.target == id)
                    .collect();
                self.temporary(key, values);
            }
        } else {
            self.suppressed = false;
            if self.condition.is_some() {
                self.end_condition();
            }
        }
        if self.pending == 0 {
            if let Some(f) = &self.fade {
                let part = f.start.elapsed().as_secs_f64() / f64::from(f.seconds);
                let mut values = interpolate(&f.from, &f.to, part);
                values.retain(|id, v| self.screens.iter().any(|s| &s.id == id && s.value != *v));
                if part >= 1. {
                    self.fade = None
                }
                self.apply(values);
            }
        }
    }
    pub fn schedule_values(&mut self, values: Levels) {
        if self.condition.is_some() {
            let mut immediate = Levels::new();
            for (id, v) in values {
                if let Some(base) = self.cfg.restore.get_mut(&id) {
                    *base = v
                } else {
                    immediate.insert(id, v);
                }
            }
            if let Err(e) = self.cfg.save(&self.path) {
                self.message = e
            }
            self.apply(immediate);
        } else if self.cfg.options.fade > 0 {
            self.fade = Some(Transition {
                from: self.snapshot(),
                to: values,
                start: Instant::now(),
                seconds: self.cfg.options.fade,
            });
        } else {
            self.apply(values)
        }
    }
    pub fn key_step(&mut self, dir: i16) {
        self.manual();
        let by = dir * i16::from(self.cfg.step);
        let target = &self.cfg.options.key_target;
        if target.is_empty() {
            self.step(by);
            return;
        }
        let (x, y) = platform::cursor();
        if let Some(s) = self.screens.iter().find(|s| {
            if target == "cursor" {
                let [l, t, r, b] = s.rect;
                x >= l && x < r && y >= t && y < b
            } else {
                &s.id == target
            }
        }) {
            let base = self.requested.get(&s.id).copied().unwrap_or(s.value);
            self.apply([(s.id.clone(), (i16::from(base) + by).clamp(0, 100) as u8)].into());
        }
    }
    pub fn ordered(&self) -> Vec<Screen> {
        let mut screens = self.screens.clone();
        screens.sort_by_key(|s| {
            self.cfg
                .options
                .order
                .iter()
                .position(|k| k == &s.id)
                .unwrap_or(usize::MAX)
        });
        screens
    }
    pub fn check_update(&mut self, proxy: EventLoopProxy<Msg>, manual: bool) {
        if self.checking
            || (!manual
                && (!self.cfg.options.background_updates
                    || self.cfg.options.repository.is_empty()
                    || Local::now()
                        .timestamp()
                        .saturating_sub(self.cfg.last_update)
                        < 86400))
        {
            return;
        }
        self.checking = true;
        self.cfg.last_update = Local::now().timestamp();
        let _ = self.cfg.save(&self.path);
        let repo = self.cfg.options.repository.clone();
        let en = self.english();
        std::thread::spawn(move || {
            let r = transfer::version_check(&repo, en);
            let _ = proxy.send_event(Msg::Update(r.unwrap_or_else(|e| e)));
        });
    }
    pub fn import(&mut self, mapping: BTreeMap<String, String>) -> Result<(), String> {
        let b = self
            .importing
            .as_ref()
            .ok_or("Select a file first")?
            .clone();
        let mut used = std::collections::BTreeSet::new();
        if mapping.iter().any(|(old, new)| {
            !b.monitors.contains_key(old)
                || (!new.is_empty()
                    && (!used.insert(new) || !self.screens.iter().any(|s| &s.id == new)))
        }) {
            return Err("Invalid monitor mapping".into());
        }
        let mut config = self.cfg.clone();
        config.profiles = b.profiles;
        for p in &mut config.profiles {
            p.levels = std::mem::take(&mut p.levels)
                .into_iter()
                .filter_map(|(id, value)| {
                    mapping
                        .get(&id)
                        .filter(|s| !s.is_empty())
                        .map(|s| (s.clone(), value))
                })
                .collect()
        }
        config.rules = b.rules;
        config.schedule = false;
        config.up = b.up;
        config.down = b.down;
        config.toggle = b.toggle;
        config.hotkeys = b.hotkeys;
        config.options.city = b.city;
        config.options.latitude = b.latitude;
        config.options.longitude = b.longitude;
        for t in [&mut config.options.idle, &mut config.options.lock] {
            if !t.profile.is_empty() && !config.profiles.iter().any(|p| p.id == t.profile) {
                t.enabled = false;
                t.profile.clear();
            }
        }
        self.binds(config.hotkeys, [&config.up, &config.down, &config.toggle])?;
        if let Err(e) = config.save(&self.path) {
            let old = self.cfg.clone();
            self.binds(old.hotkeys, [&old.up, &old.down, &old.toggle])?;
            return Err(e);
        }
        self.cfg = config;
        self.importing = None;
        self.last_rule = None;
        self.checked_minute = None;
        self.next_rule = None;
        self.active_profile.clear();
        self.fade = None;
        Ok(())
    }
}
pub fn language(s: &str) -> bool {
    s == "en"
        || (s == "system"
            && unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3ff
                != 0x19)
}
