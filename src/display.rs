use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    mem::{size_of, zeroed},
    ptr::null_mut,
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Devices::Display::*, Foundation::*, Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};
use wmi::WMIConnection;

#[derive(Clone, Serialize, Debug)]
pub struct Screen {
    pub id: String,
    pub name: String,
    pub mode: String,
    pub value: u8,
    pub rect: [i32; 4],
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Identity {
    instance_name: String,
    user_friendly_name: Option<Vec<u16>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Internal {
    instance_name: String,
    current_brightness: u8,
    level: Vec<u8>,
}
#[derive(Deserialize)]
#[serde(rename = "WmiMonitorBrightnessMethods")]
struct Methods {
    #[serde(rename = "__PATH")]
    path: String,
    #[serde(rename = "InstanceName")]
    id: String,
}
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct WmiArgs {
    timeout: u32,
    brightness: u8,
}
fn string(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|v| *v == 0).unwrap_or(s.len())])
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
struct Physical(HANDLE);
impl Drop for Physical {
    fn drop(&mut self) {
        unsafe {
            DestroyPhysicalMonitor(self.0);
        }
    }
}
enum Control {
    Internal(String, Vec<u8>),
    External(Physical, bool, u32, u32),
    Shade,
}
pub struct Displays {
    wmi: Option<WMIConnection>,
    pub screens: Vec<Screen>,
    controls: Vec<Control>,
}
unsafe extern "system" fn collect(h: HMONITOR, _: HDC, _: *mut RECT, arg: LPARAM) -> BOOL {
    unsafe { (*(arg as *mut Vec<HMONITOR>)).push(h) };
    1
}
fn read_ddc(h: HANDLE, vcp: bool) -> Option<(u32, u32, u32)> {
    let (mut low, mut value, mut high, mut kind) = (0, 0, 0, 0);
    let ok = unsafe {
        if vcp {
            GetVCPFeatureAndVCPFeatureReply(h, 0x10, &mut kind, &mut value, &mut high)
        } else {
            GetMonitorBrightness(h, &mut low, &mut value, &mut high)
        }
    };
    (ok != 0 && high > low && (low..=high).contains(&value)).then_some((low, value, high))
}
fn percent(v: u32, low: u32, high: u32) -> u8 {
    ((v - low) as f64 * 100.0 / (high - low) as f64).round() as u8
}
impl Displays {
    pub fn scan() -> Self {
        let wmi = WMIConnection::with_namespace_path("ROOT\\WMI").ok();
        let mut names = HashMap::new();
        let mut internals = HashMap::new();
        if let Some(w) = &wmi {
            for row in w
                .raw_query::<Identity>(
                    "SELECT InstanceName,UserFriendlyName FROM WmiMonitorID WHERE Active=TRUE",
                )
                .unwrap_or_default()
            {
                if let Some(data) = row.user_friendly_name {
                    names.insert(row.instance_name.to_uppercase(), string(&data));
                }
            }
            let methods = w
                .raw_query::<Methods>("SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE")
                .unwrap_or_default();
            for row in w.raw_query::<Internal>("SELECT InstanceName,CurrentBrightness,Level FROM WmiMonitorBrightness WHERE Active=TRUE").unwrap_or_default(){
                if let Some(m)=methods.iter().find(|m|m.id.eq_ignore_ascii_case(&row.instance_name)){
                    internals.insert(row.instance_name.to_uppercase(),(m.path.clone(),row));
                }
            }
        }
        let mut result = Self {
            wmi,
            screens: vec![],
            controls: vec![],
        };
        let mut logical = Vec::<HMONITOR>::new();
        unsafe {
            EnumDisplayMonitors(
                null_mut(),
                std::ptr::null(),
                Some(collect),
                &mut logical as *mut _ as isize,
            );
        }
        for h in logical {
            unsafe {
                let mut info: MONITORINFOEXW = zeroed();
                info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
                if GetMonitorInfoW(h, &mut info.monitorInfo) == 0 {
                    continue;
                }
                let r = info.monitorInfo.rcMonitor;
                let mut n = 0;
                GetNumberOfPhysicalMonitorsFromHMONITOR(h, &mut n);
                let mut ph = vec![zeroed::<PHYSICAL_MONITOR>(); n as usize];
                if n > 0 && GetPhysicalMonitorsFromHMONITOR(h, n, ph.as_mut_ptr()) == 0 {
                    ph.clear()
                }
                for i in 0..ph.len().max(1) {
                    let mut dev: DISPLAY_DEVICEW = zeroed();
                    dev.cb = size_of::<DISPLAY_DEVICEW>() as u32;
                    EnumDisplayDevicesW(info.szDevice.as_ptr(), i as u32, &mut dev, 1);
                    let path = string(&dev.DeviceID);
                    let base = path
                        .trim_start_matches(r"\\?\")
                        .split("#{")
                        .next()
                        .unwrap_or("")
                        .replace('#', "\\");
                    let id = if base.is_empty() {
                        format!("{}-{}", string(&info.szDevice), i)
                    } else {
                        format!("{base}_0").to_uppercase()
                    };
                    let mut name = names
                        .get(&id)
                        .filter(|s| !s.is_empty())
                        .cloned()
                        .unwrap_or_else(|| string(&dev.DeviceString));
                    if name.is_empty() {
                        name = string(&info.szDevice)
                    }
                    let physical = ph.get(i).map(|p| Physical(p.hPhysicalMonitor));
                    let (mode, value, control) = if let Some((path, row)) = internals.remove(&id) {
                        name = format!("Ноутбук · {}", id.split('\\').nth(1).unwrap_or("Панель"));
                        (
                            "WMI",
                            row.current_brightness,
                            Control::Internal(path, row.level),
                        )
                    } else if let Some((p, vcp, (low, v, high))) = physical.and_then(|p| {
                        let res = [true, false]
                            .into_iter()
                            .find_map(|vcp| read_ddc(p.0, vcp).map(|v| (vcp, v)));
                        res.map(|(vcp, v)| (p, vcp, v))
                    }) {
                        (
                            "DDC/CI",
                            percent(v, low, high),
                            Control::External(p, vcp, low, high),
                        )
                    } else {
                        ("Затемнение", 100, Control::Shade)
                    };
                    result.screens.push(Screen {
                        id,
                        name,
                        mode: mode.into(),
                        value,
                        rect: [r.left, r.top, r.right, r.bottom],
                    });
                    result.controls.push(control);
                }
            }
        }
        result
    }
    pub fn set(&mut self, id: &str, value: u8) -> Result<u8, String> {
        let i = self
            .screens
            .iter()
            .position(|p| p.id == id)
            .ok_or("Экран отключён")?;
        let actual = match &self.controls[i] {
            Control::Shade => value.clamp(10, 100),
            Control::Internal(path, levels) => {
                let w = self.wmi.as_ref().ok_or("WMI недоступен")?;
                let nearest = *levels
                    .iter()
                    .min_by_key(|v| v.abs_diff(value))
                    .unwrap_or(&value);
                let (): () = w
                    .exec_instance_method::<Methods, _>(
                        path,
                        "WmiSetBrightness",
                        WmiArgs {
                            timeout: 0,
                            brightness: nearest,
                        },
                    )
                    .map_err(|e| e.to_string())?;
                let mut confirmed = false;
                for _ in 0..5 {
                    thread::sleep(Duration::from_millis(80));
                    let rows:Vec<Internal>=w.raw_query("SELECT InstanceName,CurrentBrightness,Level FROM WmiMonitorBrightness WHERE Active=TRUE").map_err(|e|e.to_string())?;
                    confirmed = rows.iter().any(|r| {
                        r.instance_name.eq_ignore_ascii_case(id) && r.current_brightness == nearest
                    });
                    if confirmed {
                        break;
                    }
                }
                if !confirmed {
                    return Err("Панель не подтвердила яркость".into());
                }
                nearest
            }
            Control::External(p, vcp, low, high) => {
                let target =
                    *low + ((*high - *low) as f64 * f64::from(value) / 100.0).round() as u32;
                let ok = unsafe {
                    if *vcp {
                        SetVCPFeature(p.0, 0x10, target)
                    } else {
                        SetMonitorBrightness(p.0, target)
                    }
                };
                if ok == 0 {
                    return Err(std::io::Error::last_os_error().to_string());
                }
                let mut confirmed = None;
                for _ in 0..5 {
                    thread::sleep(Duration::from_millis(80));
                    if let Some((a, v, b)) = read_ddc(p.0, *vcp) {
                        if v == target {
                            confirmed = Some(percent(v, a, b));
                            break;
                        }
                    }
                }
                confirmed.ok_or("Монитор не подтвердил яркость")?
            }
        };
        self.screens[i].value = actual;
        Ok(actual)
    }
}
// Overlays live on the window thread and are never focusable.
fn create_shade(rect: [i32; 4]) -> Result<HWND, String> {
    // A STATIC/SS_BLACKRECT uses COLOR_WINDOWFRAME, which can be gray.
    // The overlay must paint RGB(0,0,0) in every Windows theme.
    static CLASS: std::sync::OnceLock<Result<u16, String>> = std::sync::OnceLock::new();
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let class = CLASS
            .get_or_init(|| {
                let name = wide("Luma.BlackShade");
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(DefWindowProcW),
                    hInstance: instance,
                    hbrBackground: GetStockObject(BLACK_BRUSH),
                    lpszClassName: name.as_ptr(),
                    ..zeroed()
                };
                let atom = RegisterClassW(&wc);
                if atom == 0 {
                    Err(std::io::Error::last_os_error().to_string())
                } else {
                    Ok(atom)
                }
            })
            .as_ref()
            .map_err(Clone::clone)?;
        let [x, y, right, bottom] = rect;
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            usize::from(*class) as *const u16,
            std::ptr::null(),
            WS_POPUP,
            x,
            y,
            right - x,
            bottom - y,
            null_mut(),
            null_mut(),
            instance,
            null_mut(),
        );
        if h.is_null() {
            Err(std::io::Error::last_os_error().to_string())
        } else {
            Ok(h)
        }
    }
}
pub struct Shades(HashMap<String, HWND>);
impl Shades {
    pub fn new() -> Self {
        Self(HashMap::new())
    }
    pub fn sync(&mut self, screens: &[Screen]) -> Result<(), String> {
        unsafe {
            self.0.retain(|id, h| {
                let keep = screens
                    .iter()
                    .any(|s| s.id == *id && s.mode == "Затемнение" && s.value < 100);
                if !keep {
                    DestroyWindow(*h);
                }
                keep
            });
            for s in screens
                .iter()
                .filter(|s| s.mode == "Затемнение" && s.value < 100)
            {
                let [x, y, right, bottom] = s.rect;
                let h = match self.0.entry(s.id.clone()) {
                    std::collections::hash_map::Entry::Occupied(e) => *e.get(),
                    std::collections::hash_map::Entry::Vacant(e) => {
                        *e.insert(create_shade(s.rect)?)
                    }
                };
                if SetLayeredWindowAttributes(
                    h,
                    0,
                    ((100 - s.value) as f32 * 2.55).round() as u8,
                    LWA_ALPHA,
                ) == 0
                    || SetWindowPos(
                        h,
                        HWND_TOPMOST,
                        x,
                        y,
                        right - x,
                        bottom - y,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    ) == 0
                {
                    return Err(std::io::Error::last_os_error().to_string());
                }
            }
            Ok(())
        }
    }
}
impl Drop for Shades {
    fn drop(&mut self) {
        for (_, h) in self.0.drain() {
            unsafe {
                DestroyWindow(h);
            }
        }
    }
}
