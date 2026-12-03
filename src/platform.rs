use crate::{Msg, display::Screen, wide};
use std::{
    mem::{size_of, zeroed},
    ptr::null_mut,
    time::Instant,
};
use tao::event_loop::EventLoopProxy;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{RemoteDesktop::*, SystemInformation::GetTickCount},
    UI::{
        Input::{KeyboardAndMouse::*, *},
        Shell::*,
        WindowsAndMessaging::*,
    },
};

pub fn idle_seconds() -> u64 {
    unsafe {
        let mut i = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        if GetLastInputInfo(&mut i) == 0 {
            return 0;
        }
        u64::from(GetTickCount().wrapping_sub(i.dwTime)) / 1000
    }
}
pub fn is_locked() -> bool {
    unsafe {
        let mut buf = null_mut();
        let mut len = 0;
        if WTSQuerySessionInformationW(
            null_mut(),
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut buf,
            &mut len,
        ) == 0
        {
            return false;
        }
        let locked = len as usize >= size_of::<WTSINFOEXW>() && {
            let info = &*(buf as *const WTSINFOEXW);
            info.Level == 1 && info.Data.WTSInfoExLevel1.SessionFlags == 0
        };
        WTSFreeMemory(buf.cast());
        locked
    }
}
pub struct Notifications {
    hwnd: HWND,
    proxy: Box<EventLoopProxy<Msg>>,
    pub registered: bool,
}
impl Notifications {
    pub fn new(hwnd: HWND, p: EventLoopProxy<Msg>) -> Result<Self, String> {
        unsafe {
            let proxy = Box::new(p);
            if SetWindowSubclass(hwnd, Some(proc), 18, (&*proxy as *const _) as usize) == 0 {
                return Err("Windows event subscription failed".into());
            }
            let registered = WTSRegisterSessionNotification(hwnd, 0) != 0;
            Ok(Self {
                hwnd,
                proxy,
                registered,
            })
        }
    }
}
impl Drop for Notifications {
    fn drop(&mut self) {
        unsafe {
            let _ = &self.proxy;
            if self.registered {
                WTSUnRegisterSessionNotification(self.hwnd);
            }
            RemoveWindowSubclass(self.hwnd, Some(proc), 18);
        }
    }
}
unsafe extern "system" fn proc(
    h: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    unsafe {
        let p = &*(data as *const EventLoopProxy<Msg>);
        match m {
            WM_WTSSESSION_CHANGE if w == 7 || w == 8 => {
                let _ = p.send_event(Msg::Lock(w == 7));
            }
            WM_DISPLAYCHANGE | WM_DEVICECHANGE => {
                let _ = p.send_event(Msg::Topology);
            }
            WM_POWERBROADCAST if w == 18 || w == 7 => {
                let _ = p.send_event(Msg::Topology);
            }
            WM_ACTIVATE if w & 0xffff == 0 => {
                let _ = p.send_event(Msg::Blur);
            }
            WM_INPUT => {
                let mut raw: RAWINPUT = zeroed();
                let mut n = size_of::<RAWINPUT>() as u32;
                if GetRawInputData(
                    l as _,
                    RID_INPUT,
                    (&mut raw as *mut RAWINPUT).cast(),
                    &mut n,
                    size_of::<RAWINPUTHEADER>() as u32,
                ) == n
                    && raw.header.dwType == RIM_TYPEMOUSE
                {
                    let buttons = raw.data.mouse.Anonymous.Anonymous;
                    if u32::from(buttons.usButtonFlags) & RI_MOUSE_WHEEL != 0 {
                        let _ = p.send_event(Msg::Wheel(buttons.usButtonData as i16));
                    }
                }
            }
            _ => {}
        }
        DefSubclassProc(h, m, w, l)
    }
}
pub fn wheel_tracking(hwnd: HWND, on: bool) {
    unsafe {
        let dev = RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage: 2,
            dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
            hwndTarget: if on { hwnd } else { null_mut() },
        };
        RegisterRawInputDevices(&dev, 1, size_of::<RAWINPUTDEVICE>() as u32);
    }
}
pub fn open_repository(repo: &str) -> Result<(), String> {
    let url = wide(&format!("https://github.com/{repo}"));
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            wide("open").as_ptr(),
            url.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize <= 32 {
        Err("GitHub: browser unavailable".into())
    } else {
        Ok(())
    }
}
pub fn cursor() -> (i32, i32) {
    let mut pt = POINT { x: 0, y: 0 };
    unsafe {
        GetCursorPos(&mut pt);
    }
    (pt.x, pt.y)
}
pub fn outside(window: HWND) -> bool {
    unsafe {
        let active = GetForegroundWindow();
        !active.is_null()
            && active != window
            && GetAncestor(active, GA_ROOTOWNER) != window
            && IsChild(window, active) == 0
    }
}
pub struct Labels {
    windows: Vec<HWND>,
    font: HFONT,
    pub since: Instant,
}
impl Labels {
    pub fn show(screens: &[Screen]) -> Self {
        unsafe {
            let font = CreateFontW(
                -64,
                0,
                0,
                0,
                600,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                wide("Segoe UI").as_ptr(),
            );
            let mut windows = vec![];
            for (i, s) in screens.iter().enumerate() {
                let [x, y, r, b] = s.rect;
                let h = CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    wide("STATIC").as_ptr(),
                    wide(&(i + 1).to_string()).as_ptr(),
                    WS_POPUP | WS_BORDER | 0x201,
                    (x + r) / 2 - 72,
                    (y + b) / 2 - 55,
                    144,
                    110,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                );
                if !h.is_null() {
                    SendMessageW(h, WM_SETFONT, font as usize, 1);
                    ShowWindow(h, SW_SHOWNOACTIVATE);
                    windows.push(h);
                }
            }
            Self {
                windows,
                font,
                since: Instant::now(),
            }
        }
    }
}
impl Drop for Labels {
    fn drop(&mut self) {
        unsafe {
            for h in self.windows.drain(..) {
                DestroyWindow(h);
            }
            DeleteObject(self.font);
        }
    }
}
