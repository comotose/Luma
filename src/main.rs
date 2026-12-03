#![windows_subsystem = "windows"]
mod automation;
mod control;
mod display;
mod model;
mod platform;
mod transfer;
use chrono::Local;
use display::{Displays, Screen, Shades};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use model::{Config, Levels, Preference, Profile, Rule};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::{
    path::PathBuf,
    ptr::null_mut,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use tao::platform::windows::WindowExtWindows;
use tao::{
    dpi::{LogicalSize, PhysicalPosition},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::WindowBuilder,
};
use tray_icon::{
    MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};
use windows_sys::Win32::{
    Foundation::*, Graphics::Gdi::*, System::Threading::*, UI::WindowsAndMessaging::*,
};
use winreg::{RegKey, enums::*};
use wry::{WebView, WebViewBuilder};

enum Msg {
    Ui(String),
    Scanned(Vec<Screen>),
    Applied(Vec<(String, u8)>, Vec<String>, WriteKind),
    Quick(i32, i32),
    Open,
    Exit,
    Key(u32),
    Lock(bool),
    Topology,
    Blur,
    Hover(bool),
    Wheel(i16),
    Update(String),
}
#[derive(Copy, Clone, PartialEq)]
enum WriteKind {
    Normal,
    Temporary,
    Restore,
}
enum Work {
    Scan,
    Apply(Levels, WriteKind),
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Cmd {
    Ready,
    Manual,
    Identify,
    Export,
    ImportOpen,
    ImportCancel,
    ImportApply {
        mapping: BTreeMap<String, String>,
    },
    UpdateCheck,
    OpenRepository,
    Consent {
        id: String,
        on: bool,
    },
    Order {
        ids: Vec<String>,
    },
    Refresh,
    Full,
    Hide,
    Set {
        id: String,
        value: u8,
    },
    All {
        value: u8,
    },
    Step {
        dir: i8,
    },
    ProfileSave {
        name: String,
    },
    ProfileApply {
        id: String,
    },
    ProfileRemove {
        id: String,
    },
    RuleSave {
        rule: Rule,
    },
    RuleRemove {
        id: String,
    },
    Schedule {
        on: bool,
    },
    Settings {
        options: automation::Options,
        theme: String,
        step: u8,
        hotkeys: bool,
        up: String,
        down: String,
        toggle: String,
        startup: bool,
    },
    Device {
        id: String,
        name: String,
        min: u8,
        max: u8,
    },
}
fn worker(proxy: EventLoopProxy<Msg>) -> mpsc::Sender<Work> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut displays = Displays::scan();
        let _ = proxy.send_event(Msg::Scanned(displays.screens.clone()));
        for job in rx {
            match job {
                Work::Scan => {
                    displays = Displays::scan();
                    let _ = proxy.send_event(Msg::Scanned(displays.screens.clone()));
                }
                Work::Apply(levels, kind) => {
                    let mut done = vec![];
                    let mut errors = vec![];
                    for (id, value) in levels {
                        match displays.set(&id, value) {
                            Ok(v) => done.push((id, v)),
                            Err(e) => {
                                let name = displays
                                    .screens
                                    .iter()
                                    .find(|x| x.id == id)
                                    .map(|x| x.name.as_str())
                                    .unwrap_or("Экран");
                                errors.push(format!("{name}: {e}"));
                            }
                        }
                    }
                    let _ = proxy.send_event(Msg::Applied(done, errors, kind));
                }
            }
        }
    });
    tx
}
fn startup(on: bool) -> Result<(), String> {
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Run",
            KEY_SET_VALUE,
        )
        .map_err(|e| e.to_string())?;
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        key.set_value("LumaBrightness", &format!("\"{}\" --tray", exe.display()))
            .map_err(|e| e.to_string())
    } else {
        match key.delete_value("LumaBrightness") {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}
fn id() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        .to_string()
}
struct State {
    cfg: Config,
    path: PathBuf,
    screens: Vec<Screen>,
    tx: mpsc::Sender<Work>,
    registered: Vec<HotKey>,
    manager: GlobalHotKeyManager,
    last_rule: Option<String>,
    checked_minute: Option<i64>,
    next_rule: Option<String>,
    message: String,
    quick: bool,
    scanning: bool,
    pending: usize,
    requested: Levels,
    master_target: Option<u8>,
    active_profile: String,
    condition: Option<String>,
    locked: Option<Instant>,
    suppressed: bool,
    fade: Option<control::Transition>,
    importing: Option<transfer::Bundle>,
    checking: bool,
    update_status: String,
}
impl State {
    fn send(&self, web: &WebView) {
        let snapshot = serde_json::json!({"config":self.cfg,"screens":self.ordered(),"masterTarget":self.master_target,"active":self.active_profile,"condition":self.condition,"update":self.update_status,"importing":self.importing,"en":self.english(),"next":self.next_rule,"quick":self.quick,"message":self.message,"scanning":self.scanning,"busy":self.pending>0});
        let _ = web.evaluate_script(&format!("window.receive?.({snapshot})"));
    }
    fn apply(&mut self, values: Levels) {
        self.write_levels(values, WriteKind::Normal)
    }
    fn write_levels(&mut self, mut values: Levels, kind: WriteKind) {
        self.master_target = None;
        values.retain(|id, v| {
            if let Some(s) = self.screens.iter().find(|s| &s.id == id) {
                if s.mode == "Затемнение" && !self.cfg.shades.contains_key(id) {
                    return false;
                }
                let (min, max) = self.cfg.limits(id, s.mode == "Затемнение");
                *v = (*v).clamp(min, max);
                true
            } else {
                false
            }
        });
        if !values.is_empty() && self.tx.send(Work::Apply(values.clone(), kind)).is_ok() {
            self.requested.extend(values);
            self.pending += 1;
        }
    }
    fn step(&mut self, by: i16) {
        self.apply(
            self.screens
                .iter()
                .map(|s| {
                    let base = self.requested.get(&s.id).copied().unwrap_or(s.value);
                    (s.id.clone(), (i16::from(base) + by).clamp(0, 100) as u8)
                })
                .collect(),
        );
    }
    fn tick(&mut self) {
        if self.screens.is_empty() || self.scanning {
            return;
        }
        let now = Local::now();
        let minute = now.naive_local().and_utc().timestamp().div_euclid(60);
        if self.checked_minute == Some(minute) {
            return;
        }
        self.checked_minute = Some(minute);
        self.next_rule = self.cfg.scheduled(now.naive_local(), true).map(|(d, r)| {
            format!(
                "{} · {}",
                d.format("%d.%m %H:%M"),
                self.cfg
                    .profiles
                    .iter()
                    .find(|p| p.id == r.profile)
                    .map(|p| p.name.as_str())
                    .unwrap_or("")
            )
        });
        if let Some((date, rule)) = self.cfg.current_rule(now.naive_local()) {
            let key = format!("{}:{}:{}", date, rule.id, rule.profile);
            if self.last_rule.as_ref() != Some(&key) {
                let values = self
                    .cfg
                    .profiles
                    .iter()
                    .find(|p| p.id == rule.profile)
                    .unwrap()
                    .levels
                    .clone();
                self.active_profile = rule.profile.clone();
                self.last_rule = Some(key);
                self.schedule_values(values);
            }
        } else {
            self.last_rule = None
        }
    }
    fn binds(&mut self, on: bool, keys: [&str; 3]) -> Result<(), String> {
        let mut new = vec![];
        if on {
            for key in keys {
                let k: HotKey = key
                    .parse()
                    .map_err(|_| format!("Неизвестное сочетание: {key}"))?;
                if k.mods.is_empty() || new.contains(&k) {
                    return Err("Укажите три разных сочетания с Ctrl, Alt, Shift или Win".into());
                }
                new.push(k);
            }
        }
        let mut added = vec![];
        for &k in &new {
            if !self.registered.contains(&k) {
                if self.manager.register(k).is_err() {
                    for a in added {
                        let _ = self.manager.unregister(a);
                    }
                    return Err("Сочетание занято другой программой".into());
                }
                added.push(k);
            }
        }
        for k in &self.registered {
            if !new.contains(k) {
                let _ = self.manager.unregister(*k);
            }
        }
        self.registered = new;
        Ok(())
    }
    fn command(&mut self, cmd: Cmd) -> Result<(), String> {
        if matches!(
            &cmd,
            Cmd::Set { .. } | Cmd::All { .. } | Cmd::Step { .. } | Cmd::ProfileApply { .. }
        ) {
            self.manual()
        }
        match cmd {
            Cmd::OpenRepository => {
                let options = &self.cfg.options;
                options.validate()?;
                if !options.repository.is_empty() {
                    platform::open_repository(&options.repository)?;
                }
                return Ok(());
            }
            Cmd::Manual => {
                self.manual();
                return Ok(());
            }
            Cmd::Consent { id, on } => {
                if !self
                    .screens
                    .iter()
                    .any(|s| s.id == id && s.mode == "Затемнение")
                {
                    return Err("Unknown display".into());
                }
                if on {
                    self.cfg.shades.entry(id).or_insert(100);
                } else {
                    self.cfg.shades.remove(&id);
                    self.cfg.restore.remove(&id);
                    if let Some(s) = self.screens.iter_mut().find(|s| s.id == id) {
                        s.value = 100;
                    }
                }
            }
            Cmd::Order { ids } => {
                let set: std::collections::BTreeSet<_> = ids.iter().collect();
                if set.len() != ids.len()
                    || ids
                        .iter()
                        .any(|id| !self.screens.iter().any(|s| &s.id == id))
                {
                    return Err("Invalid order".into());
                }
                self.cfg.options.order = ids;
            }
            Cmd::ImportApply { mapping } => return self.import(mapping),
            Cmd::Refresh => {
                if !self.scanning {
                    self.scanning = true;
                    let _ = self.tx.send(Work::Scan);
                }
                return Ok(());
            }
            Cmd::Set { id, value } => {
                self.apply([(id, value)].into());
                return Ok(());
            }
            Cmd::All { value } => {
                self.apply(self.screens.iter().map(|s| (s.id.clone(), value)).collect());
                self.master_target = Some(value.min(100));
                return Ok(());
            }
            Cmd::Step { dir } => {
                self.step(i16::from(dir.signum()) * i16::from(self.cfg.step));
                return Ok(());
            }
            Cmd::Device { id, name, min, max } => {
                let s = self
                    .screens
                    .iter()
                    .find(|s| s.id == id)
                    .ok_or("Экран отключён")?;
                if max > 100 || min >= max || (s.mode == "Затемнение" && min < 10) {
                    return Err("Проверьте границы яркости".into());
                }
                self.cfg.devices.insert(
                    id,
                    Preference {
                        name: name.trim().chars().take(40).collect(),
                        min,
                        max,
                    },
                );
            }
            Cmd::ProfileSave { name } => {
                let name = name.trim();
                if name.is_empty() || self.screens.is_empty() {
                    return Err("Нужны имя профиля и подключённый экран".into());
                }
                if self.pending != 0 {
                    return Err("Подождите подтверждения яркости".into());
                }
                let levels = self
                    .screens
                    .iter()
                    .map(|s| (s.id.clone(), s.value))
                    .collect();
                if let Some(p) = self
                    .cfg
                    .profiles
                    .iter_mut()
                    .find(|p| p.name.eq_ignore_ascii_case(name))
                {
                    p.levels = levels;
                } else {
                    self.cfg.profiles.push(Profile {
                        id: id(),
                        name: name.chars().take(40).collect(),
                        levels,
                    });
                }
            }
            Cmd::ProfileApply { id } => {
                let p = self
                    .cfg
                    .profiles
                    .iter()
                    .find(|p| p.id == id)
                    .ok_or("Профиль удалён")?;
                self.active_profile = id.clone();
                self.apply(p.levels.clone());
                return Ok(());
            }
            Cmd::ProfileRemove { id } => {
                self.cfg.profiles.retain(|p| p.id != id);
                if self.active_profile == id {
                    self.active_profile.clear()
                }
                for t in [&mut self.cfg.options.idle, &mut self.cfg.options.lock] {
                    if t.profile == id {
                        t.enabled = false;
                        t.profile.clear()
                    }
                }
                self.cfg.rules.retain(|r| r.profile != id);
            }
            Cmd::RuleSave { mut rule } => {
                if !["", "sunrise", "sunset"].contains(&rule.sun.as_str())
                    || rule.offset.unsigned_abs() > 720
                    || (!rule.sun.is_empty() && self.cfg.options.city.trim().is_empty())
                    || rule.minute >= 1440
                    || rule.days == 0
                    || rule.days > 127
                    || !self.cfg.profiles.iter().any(|p| p.id == rule.profile)
                {
                    return Err("Проверьте дни, время и профиль".into());
                }
                if self.cfg.rules.iter().any(|r| {
                    r.id != rule.id
                        && r.enabled
                        && rule.enabled
                        && r.sun == rule.sun
                        && (if r.sun.is_empty() {
                            r.minute == rule.minute
                        } else {
                            r.offset == rule.offset
                        })
                        && r.days & rule.days != 0
                }) {
                    return Err("На это время уже назначен профиль".into());
                }
                if rule.id.is_empty() {
                    rule.id = id()
                }
                self.cfg.rules.retain(|r| r.id != rule.id);
                self.cfg.rules.push(rule);
                self.cfg.rules.sort_by_key(|r| r.minute);
            }
            Cmd::RuleRemove { id } => self.cfg.rules.retain(|r| r.id != id),
            Cmd::Schedule { on } => {
                self.cfg.schedule = on;
                self.last_rule = None;
            }
            Cmd::Settings {
                options,
                theme,
                step,
                hotkeys,
                up,
                down,
                toggle,
                startup: start,
            } => {
                if !["system", "dark", "light"].contains(&theme.as_str())
                    || !(1..=25).contains(&step)
                {
                    return Err("Проверьте настройки".into());
                }
                options.validate()?;
                self.binds(hotkeys, [&up, &down, &toggle])?;
                if start != self.cfg.startup {
                    if let Err(e) = startup(start) {
                        let c = self.cfg.clone();
                        self.binds(c.hotkeys, [&c.up, &c.down, &c.toggle])?;
                        return Err(e);
                    }
                }
                self.cfg.options = options;
                self.cfg.theme = theme;
                self.cfg.step = step;
                self.cfg.hotkeys = hotkeys;
                self.cfg.up = up;
                self.cfg.down = down;
                self.cfg.toggle = toggle;
                self.cfg.startup = start;
            }
            _ => return Ok(()),
        }
        self.cfg.save(&self.path)?;
        self.checked_minute = None;
        self.tick();
        Ok(())
    }
}
fn near_tray(win: &tao::window::Window, x: i32, y: i32, height: f64) {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return;
        }
        let r = info.rcWork;
        let scale = win
            .available_monitors()
            .find(|m| {
                let p = m.position();
                p.x == info.rcMonitor.left && p.y == info.rcMonitor.top
            })
            .map(|m| m.scale_factor())
            .unwrap_or(win.scale_factor());
        let w = (380.0 * scale) as i32;
        let h = (height * scale) as i32;
        win.set_outer_position(PhysicalPosition::new(
            (x - w / 2).clamp(r.left, (r.right - w).max(r.left)),
            (y - h - 8).clamp(r.top, (r.bottom - h - 8).max(r.top)),
        ));
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn main() {
    if let Err(e) = run() {
        unsafe {
            MessageBoxW(
                null_mut(),
                wide(&e).as_ptr(),
                wide("Luma").as_ptr(),
                MB_ICONERROR,
            );
        }
    }
}
fn run() -> Result<(), String> {
    if std::env::args().any(|s| s == "--diagnose") {
        println!(
            "{}",
            serde_json::to_string_pretty(&Displays::scan().screens).unwrap()
        );
        return Ok(());
    }
    // A second launch opens the first instance, including when its window is hidden.
    let signal = unsafe {
        CreateEventW(
            std::ptr::null(),
            0,
            0,
            wide("Local\\LumaBrightness.Open.1").as_ptr(),
        )
    };
    if signal.is_null() {
        return Err(std::io::Error::last_os_error().to_string());
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            SetEvent(signal);
            CloseHandle(signal);
        }
        return Ok(());
    }
    let path = model::directory().join("settings.json");
    let mut first_run = !path.exists();
    let cfg = Config::load(&path)?;
    let event_loop = EventLoopBuilder::<Msg>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = WindowBuilder::new()
        .with_title(if control::language(&cfg.options.language) {
            "Luma · Display brightness"
        } else {
            "Luma · Яркость экранов"
        })
        .with_visible(false)
        .with_inner_size(LogicalSize::new(900.0, 650.0))
        .build(&event_loop)
        .map_err(|e| e.to_string())?;
    let pixels = image::load_from_memory(include_bytes!("../assets/luma.png"))
        .map_err(|e| e.to_string())?
        .to_rgba8()
        .into_raw();
    window.set_window_icon(tao::window::Icon::from_rgba(pixels.clone(), 64, 64).ok());
    let en = control::language(&cfg.options.language);
    let open = MenuItem::new(
        if en {
            "Open Luma"
        } else {
            "Открыть Luma"
        },
        true,
        None,
    );
    let brighter = MenuItem::new(if en { "Brighter" } else { "Ярче" }, true, None);
    let darker = MenuItem::new(if en { "Dimmer" } else { "Темнее" }, true, None);
    let exit = MenuItem::new(if en { "Quit" } else { "Выход" }, true, None);
    let menu = Menu::with_items(&[
        &open,
        &brighter,
        &darker,
        &PredefinedMenuItem::separator(),
        &exit,
    ])
    .map_err(|e| e.to_string())?;
    let tray = TrayIconBuilder::new()
        .with_tooltip("Luma · Яркость экранов")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_icon(tray_icon::Icon::from_rgba(pixels, 64, 64).map_err(|e| e.to_string())?)
        .build()
        .map_err(|e| e.to_string())?;
    let p = proxy.clone();
    TrayIconEvent::set_event_handler(Some(move |e| {
        match &e {
            TrayIconEvent::Enter { .. } => {
                let _ = p.send_event(Msg::Hover(true));
            }
            TrayIconEvent::Leave { .. } => {
                let _ = p.send_event(Msg::Hover(false));
            }
            _ => {}
        }
        if let TrayIconEvent::Click {
            position,
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = e
        {
            let _ = p.send_event(Msg::Quick(position.x as i32, position.y as i32));
        }
    }));
    let (open_id, exit_id, up_id) = (open.id().clone(), exit.id().clone(), brighter.id().clone());
    let p = proxy.clone();
    MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
        let msg = if e.id == open_id {
            Msg::Open
        } else if e.id == exit_id {
            Msg::Exit
        } else {
            Msg::Ui(serde_json::json!({"op":"step","dir":if e.id==up_id{1}else{-1}}).to_string())
        };
        let _ = p.send_event(msg);
    }));
    let manager = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
    let p = proxy.clone();
    GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
        if e.state == HotKeyState::Pressed {
            let _ = p.send_event(Msg::Key(e.id));
        }
    }));
    let p = proxy.clone();
    let mut context = wry::WebContext::new(Some(model::directory().join("WebView")));
    let html = include_str!("../ui/index.html")
        .replace("/*LUMA_CSS*/", include_str!("../ui/style.css"))
        .replace(
            "/*LUMA_JS*/",
            concat!(
                include_str!("../ui/app.js"),
                "\n",
                include_str!("../ui/preferences.js"),
                "\n",
                include_str!("../ui/actions.js")
            ),
        );
    let web = WebViewBuilder::new_with_web_context(&mut context)
        .with_custom_protocol("luma".into(), move |_, request| {
            let ok = request.method() == "GET" && request.uri().path() == "/";
            let body: std::borrow::Cow<'static, [u8]> = if ok {
                html.clone().into_bytes().into()
            } else {
                std::borrow::Cow::Borrowed(b"")
            };
            wry::http::Response::builder()
                .status(if ok { 200 } else { 404 })
                .header("Content-Type", "text/html; charset=utf-8")
                .body(body)
                .unwrap()
        })
        .with_url("http://luma.localhost/")
        .with_ipc_handler(move |req| {
            let _ = p.send_event(Msg::Ui(req.body().clone()));
        })
        .with_navigation_handler(|url| {
            url == "http://luma.localhost/" || url == "luma://localhost/"
        })
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .build(&window)
        .map_err(|e| e.to_string())?;
    let mut state = State {
        cfg: cfg.clone(),
        path,
        screens: vec![],
        tx: worker(proxy.clone()),
        registered: vec![],
        manager,
        last_rule: None,
        checked_minute: None,
        next_rule: None,
        message: String::new(),
        quick: false,
        scanning: true,
        pending: 0,
        requested: Levels::new(),
        master_target: None,
        active_profile: String::new(),
        condition: None,
        locked: platform::is_locked().then(Instant::now),
        suppressed: false,
        fade: None,
        importing: None,
        checking: false,
        update_status: String::new(),
    };
    if let Err(e) = state.binds(cfg.hotkeys, [&cfg.up, &cfg.down, &cfg.toggle]) {
        state.message = e;
    }
    let mut shades = Shades::new();
    let mut last_tick = Instant::now();
    let mut full_pos = window.outer_position().ok();
    let mut full_size = window.inner_size();
    let hwnd = window.hwnd() as HWND;
    let notifications = platform::Notifications::new(hwnd, proxy.clone())?;
    let mut rescan = None;
    let mut labels: Option<platform::Labels> = None;
    let mut wheel = 0i32;
    let mut quick_open = Instant::now();
    let mut closing = false;

    if !std::env::args().any(|s| s == "--tray") {
        window.set_visible(true);
        window.set_focus();
    }
    event_loop.run(move |event, _, flow| {
        let _keep = &tray;
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_secs(1));
        if last_tick.elapsed() >= Duration::from_secs(1) {
            last_tick = Instant::now();
            if unsafe { WaitForSingleObject(signal, 0) } == WAIT_OBJECT_0 {
                let _ = proxy.send_event(Msg::Open);
            }
            if rescan.is_some_and(|t: Instant| t.elapsed() > Duration::from_millis(650))
                && !state.scanning
            {
                rescan = None;
                let _ = state.command(Cmd::Refresh);
            }
            if labels
                .as_ref()
                .is_some_and(|l| l.since.elapsed() > Duration::from_secs(2))
            {
                labels = None;
            }
            if !notifications.registered && state.cfg.options.lock.enabled {
                let locked = platform::is_locked();
                if locked != state.locked.is_some() {
                    state.locked = locked.then(Instant::now);
                }
            }
            if !closing {
                state.automation_tick();
                state.tick();
                state.check_update(proxy.clone(), false);
            }
            if closing && state.pending == 0 {
                *flow = ControlFlow::Exit;
                return;
            }
        }
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => window.set_visible(false),
            Event::UserEvent(msg) => {
                match msg {
                    Msg::Exit => {
                        if state.condition.is_some() {
                            state.end_condition();
                        }
                        closing = true;
                        if state.pending == 0 {
                            *flow = ControlFlow::Exit;
                        }
                        return;
                    }
                    Msg::Topology => {
                        rescan = Some(Instant::now());
                        return;
                    }
                    Msg::Lock(on) => {
                        state.locked = on.then(Instant::now);
                        state.automation_tick();
                    }
                    Msg::Blur => {
                        if state.quick
                            && quick_open.elapsed() > Duration::from_millis(180)
                            && platform::outside(hwnd)
                        {
                            window.set_visible(false)
                        }
                        return;
                    }
                    Msg::Hover(on) => {
                        platform::wheel_tracking(hwnd, on);
                        if !on {
                            wheel = 0;
                        }
                        return;
                    }
                    Msg::Wheel(delta) => {
                        if let Some(r) = tray.rect() {
                            let (x, y) = platform::cursor();
                            let p = r.position;
                            let s = r.size;
                            if f64::from(x) >= p.x
                                && f64::from(y) >= p.y
                                && f64::from(x) < p.x + f64::from(s.width)
                                && f64::from(y) < p.y + f64::from(s.height)
                            {
                                wheel += i32::from(delta);
                                let ticks = wheel / 120;
                                wheel %= 120;
                                if ticks != 0 {
                                    state.manual();
                                    state.step(
                                        (ticks.clamp(-20, 20) as i16) * i16::from(state.cfg.step),
                                    );
                                }
                            }
                        }
                        return;
                    }
                    Msg::Update(s) => {
                        state.checking = false;
                        state.update_status = s;
                    }
                    Msg::Open => {
                        if state.quick {
                            window.set_decorations(true);
                            window.set_always_on_top(false);
                            window.set_resizable(true);
                            window.set_inner_size(full_size);
                            if let Some(pos) = full_pos {
                                window.set_outer_position(pos)
                            }
                        }
                        state.quick = false;
                        window.set_minimized(false);
                        window.set_visible(true);
                        window.set_focus();
                    }
                    Msg::Quick(x, y) => {
                        if state.quick && window.is_visible() {
                            window.set_visible(false);
                            return;
                        }
                        if !state.quick {
                            full_pos = window.outer_position().ok();
                            full_size = window.inner_size();
                        }
                        quick_open = Instant::now();
                        state.quick = true;
                        window.set_resizable(false);
                        window.set_decorations(false);
                        window.set_always_on_top(true);
                        let height =
                            (134.0 + state.screens.len() as f64 * 49.0).clamp(200.0, 580.0);
                        window.set_inner_size(LogicalSize::new(380.0, height));
                        near_tray(&window, x, y, height);
                        window.set_minimized(false);
                        window.set_visible(true);
                        window.set_focus();
                    }
                    Msg::Key(k) => match state.registered.iter().position(|v| v.id() == k) {
                        Some(0) => state.key_step(1),
                        Some(1) => state.key_step(-1),
                        Some(2) => {
                            if state.quick && window.is_visible() {
                                window.set_visible(false)
                            } else {
                                let mut pt = POINT { x: 0, y: 0 };
                                unsafe {
                                    GetCursorPos(&mut pt);
                                }
                                let _ = proxy.send_event(Msg::Quick(pt.x, pt.y));
                            }
                        }
                        _ => {}
                    },
                    Msg::Scanned(mut screens) => {
                        for s in &mut screens {
                            if s.mode == "Затемнение" {
                                s.value = state
                                    .cfg
                                    .shades
                                    .get(&s.id)
                                    .copied()
                                    .unwrap_or(100)
                                    .clamp(10, 100)
                            }
                        }
                        state.master_target = None;
                        state.scanning = false;
                        state.screens = screens;
                        if first_run && !state.screens.is_empty() {
                            first_run = false;
                            for (name, level) in [("День", 80), ("Чтение", 55), ("Вечер", 30)]
                            {
                                state.cfg.profiles.push(Profile {
                                    id: id(),
                                    name: if en {
                                        match name {
                                            "День" => "Day",
                                            "Чтение" => "Reading",
                                            _ => "Evening",
                                        }
                                    } else {
                                        name
                                    }
                                    .into(),
                                    levels: state
                                        .screens
                                        .iter()
                                        .map(|s| (s.id.clone(), level))
                                        .collect(),
                                });
                            }
                            if let Err(e) = state.cfg.save(&state.path) {
                                state.message = e;
                            }
                        }
                        if let Err(e) = shades.sync(&state.screens) {
                            state.message = e
                        }
                        if let Some(key) = state.condition.as_mut() {
                            key.push('*');
                        } else if !state.cfg.restore.is_empty() {
                            state.end_condition();
                        }
                        state.automation_tick();
                        state.tick();
                    }
                    Msg::Applied(done, errors, kind) => {
                        state.pending = state.pending.saturating_sub(1);
                        if state.pending == 0 {
                            state.requested.clear();
                        }
                        if !errors.is_empty() && state.pending == 0 {
                            state.master_target = None;
                        }
                        state.message = errors.join(" · ");
                        let mut dirty = false;
                        for (id, value) in done {
                            if kind == WriteKind::Restore
                                && state.condition.is_none()
                                && state.cfg.restore.contains_key(&id)
                            {
                                state.cfg.restore.remove(&id);
                                dirty = true;
                            }
                            if let Some(s) = state.screens.iter_mut().find(|s| s.id == id) {
                                if s.mode == "Затемнение" && !state.cfg.shades.contains_key(&id)
                                {
                                    s.value = 100;
                                    continue;
                                }
                                s.value = value;
                                if s.mode == "Затемнение"
                                    && kind != WriteKind::Temporary
                                    && state.condition.is_none()
                                {
                                    dirty |= state.cfg.shades.insert(id, value) != Some(value);
                                }
                            }
                        }
                        if let Err(e) = shades.sync(&state.screens) {
                            state.message = e
                        }
                        if dirty {
                            if let Err(e) = state.cfg.save(&state.path) {
                                state.message = e;
                            }
                        }
                    }
                    Msg::Ui(raw) => match serde_json::from_str::<Cmd>(&raw) {
                        Ok(Cmd::Identify) => {
                            labels = Some(platform::Labels::show(&state.ordered()));
                        }
                        Ok(Cmd::UpdateCheck) => state.check_update(proxy.clone(), true),
                        Ok(Cmd::ImportOpen) => match transfer::Bundle::open() {
                            Ok(b) => state.importing = b,
                            Err(e) => state.message = e,
                        },
                        Ok(Cmd::ImportCancel) => state.importing = None,
                        Ok(Cmd::Export) => {
                            let monitors = state
                                .screens
                                .iter()
                                .map(|s| {
                                    (
                                        s.id.clone(),
                                        state
                                            .cfg
                                            .devices
                                            .get(&s.id)
                                            .map(|v| v.name.clone())
                                            .filter(|v| !v.is_empty())
                                            .unwrap_or_else(|| s.name.clone()),
                                    )
                                })
                                .collect();
                            if let Err(e) = transfer::Bundle::from_config(&state.cfg, monitors)
                                .save(state.english())
                            {
                                state.message = e;
                            }
                        }
                        Ok(Cmd::Full) => {
                            let _ = proxy.send_event(Msg::Open);
                        }
                        Ok(Cmd::Hide) => window.set_visible(false),
                        Ok(Cmd::Ready) => {}
                        Ok(cmd) => {
                            let previous_en = state.english();
                            state.message = state.command(cmd).err().unwrap_or_default();
                            let en = state.english();
                            if en != previous_en {
                                open.set_text(if en {
                                    "Open Luma"
                                } else {
                                    "Открыть Luma"
                                });
                                brighter.set_text(if en { "Brighter" } else { "Ярче" });
                                darker.set_text(if en { "Dimmer" } else { "Темнее" });
                                exit.set_text(if en { "Quit" } else { "Выход" });
                                window.set_title(if en {
                                    "Luma · Display brightness"
                                } else {
                                    "Luma · Яркость экранов"
                                });
                            }
                            if let Err(e) = shades.sync(&state.screens) {
                                state.message = e;
                            }
                        }
                        Err(e) => state.message = format!("Ошибка команды: {e}"),
                    },
                }
                state.send(&web);
            }
            Event::LoopDestroyed => unsafe {
                CloseHandle(signal);
            },
            _ => {}
        }
    });
}
