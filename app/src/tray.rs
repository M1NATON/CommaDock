//! Small native Win32 tray; no polling and no webview.
use crate::preferences::Shortcut;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        UI::{
            Shell::{
                NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
                NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::*,
        },
    },
    core::w,
};
pub const CALLBACK: u32 = WM_APP + 1;
pub const RESTORE: u32 = WM_APP + 2;
pub const OPEN_SETTINGS: u32 = WM_APP + 3;
pub const EXIT: u32 = WM_APP + 4;
pub const FORWARD: u32 = WM_APP + 5;
pub const NOTIFY: u32 = WM_APP + 6;
static TASKBAR: AtomicU32 = AtomicU32::new(0);
static NOTICE: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);

/// Queues a balloon notification and wakes the tray message loop.
pub fn queue_notice(title: &str, text: &str) {
    if let Ok(mut slot) = NOTICE.lock() {
        *slot = Some((title.to_owned(), text.to_owned()));
    }
    let _ = request(NOTIFY);
}

pub fn take_notice() -> Option<(String, String)> {
    NOTICE.lock().ok().and_then(|mut slot| slot.take())
}
unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg != 0 && msg == TASKBAR.load(Ordering::Relaxed) {
        let _ = unsafe { PostMessageW(Some(hwnd), RESTORE, WPARAM(0), LPARAM(0)) };
        return LRESULT(0);
    }
    if msg == CALLBACK {
        let _ = unsafe { PostMessageW(Some(hwnd), FORWARD, wp, lp) };
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}
pub enum MenuCommand {
    Settings,
    LastResult,
    Original,
    CheckUpdate,
    Exit,
}
pub struct Tray {
    hwnd: HWND,
    data: NOTIFYICONDATAW,
    icon: HICON,
}
impl Tray {
    pub fn create(shortcut: Shortcut) -> anyhow::Result<Self> {
        unsafe {
            TASKBAR.store(
                RegisterWindowMessageW(w!("TaskbarCreated")),
                Ordering::Relaxed,
            );
            let cls = w!("CommaDock_Tray_Window_v1");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                lpszClassName: cls,
                ..Default::default()
            };
            anyhow::ensure!(
                RegisterClassW(&wc) != 0,
                "Не удалось зарегистрировать окно трея"
            );
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                cls,
                w!("CommaDock tray"),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )?;
            let ico = include_bytes!("../assets/brand.ico");
            // Choose the 32x32 ICO entry; validate offsets before FFI.
            let count = u16::from_le_bytes(ico[4..6].try_into()?) as usize;
            let entry = (0..count)
                .map(|i| 6 + 16 * i)
                .find(|&i| ico.get(i) == Some(&32) && ico.get(i + 1) == Some(&32))
                .unwrap_or(6);
            let size = u32::from_le_bytes(ico[entry + 8..entry + 12].try_into()?) as usize;
            let offset = u32::from_le_bytes(ico[entry + 12..entry + 16].try_into()?) as usize;
            let icon = match CreateIconFromResourceEx(
                ico.get(offset..offset + size)
                    .ok_or_else(|| anyhow::anyhow!("Invalid icon"))?,
                true,
                0x00030000,
                32,
                32,
                IMAGE_FLAGS(0),
            ) {
                Ok(icon) => icon,
                Err(e) => {
                    let _ = DestroyWindow(hwnd);
                    return Err(e.into());
                }
            };
            let mut data = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
                uCallbackMessage: CALLBACK,
                hIcon: icon,
                ..Default::default()
            };
            for (dst, src) in data
                .szTip
                .iter_mut()
                .zip(format!("CommaDock · {}", shortcut.label()).encode_utf16())
            {
                *dst = src;
            }
            let tray = Self { hwnd, data, icon };
            anyhow::ensure!(tray.add(), "Не удалось добавить значок в системный трей");
            Ok(tray)
        }
    }
    pub fn add(&self) -> bool {
        unsafe { Shell_NotifyIconW(NIM_ADD, &self.data).as_bool() }
    }
    pub fn notify(&self, title: &str, text: &str) {
        let mut data = self.data;
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_INFO;
        for (dst, src) in data.szInfoTitle.iter_mut().zip(title.encode_utf16()) {
            *dst = src;
        }
        for (dst, src) in data.szInfo.iter_mut().zip(text.encode_utf16()) {
            *dst = src;
        }
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }
    pub fn menu(&self) -> Option<MenuCommand> {
        unsafe {
            let menu = CreatePopupMenu().ok()?;
            let _ = AppendMenuW(menu, MF_STRING, 4, w!("Последний результат"));
            let _ = AppendMenuW(menu, MF_STRING, 5, w!("Оригинал замены"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, w!(""));
            let _ = AppendMenuW(menu, MF_STRING, 1, w!("Настройки…"));
            let _ = AppendMenuW(menu, MF_STRING, 3, w!("Проверить обновления…"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, w!(""));
            let _ = AppendMenuW(menu, MF_STRING, 2, w!("Выход"));
            let mut point = POINT::default();
            let command = if GetCursorPos(&mut point).is_ok() {
                let _ = SetForegroundWindow(self.hwnd);
                TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_RIGHTBUTTON,
                    point.x,
                    point.y,
                    None,
                    self.hwnd,
                    None,
                )
                .0
            } else {
                0
            };
            let _ = DestroyMenu(menu);
            let _ = PostMessageW(Some(self.hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            match command {
                1 => Some(MenuCommand::Settings),
                3 => Some(MenuCommand::CheckUpdate),
                4 => Some(MenuCommand::LastResult),
                5 => Some(MenuCommand::Original),
                2 => Some(MenuCommand::Exit),
                _ => None,
            }
        }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data);
            let _ = DestroyIcon(self.icon);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

pub fn request(message: u32) -> bool {
    unsafe {
        FindWindowW(w!("CommaDock_Tray_Window_v1"), w!("CommaDock tray"))
            .is_ok_and(|hwnd| PostMessageW(Some(hwnd), message, WPARAM(0), LPARAM(0)).is_ok())
    }
}
pub struct Instance(windows::Win32::Foundation::HANDLE);
impl Instance {
    pub fn acquire() -> anyhow::Result<Option<Self>> {
        use windows::Win32::{
            Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError},
            System::Threading::CreateMutexW,
        };
        unsafe {
            let handle = CreateMutexW(None, false, w!("Local\\CommaDock.Instance.v1"))?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(handle);
                return Ok(None);
            }
            Ok(Some(Self(handle)))
        }
    }
}
impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}
