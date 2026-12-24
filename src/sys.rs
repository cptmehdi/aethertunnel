//! Windows helpers: window fit, system theme, registry and the system proxy.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const INTERNET_SETTINGS: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
pub const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

#[cfg(windows)]
static SAVED_X: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(i32::MIN);
#[cfg(windows)]
static SAVED_Y: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(i32::MIN);

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Opt into per-monitor DPI awareness. The embedded manifest already asks for
/// it; this is a harmless fallback for older builds.
pub fn init_process() {
    #[cfg(windows)]
    unsafe {
        use std::ffi::c_void;
        use windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext;
        let v2 = -4isize as usize as *mut c_void;
        let _ = SetProcessDpiAwarenessContext(v2);
    }
}

#[cfg(windows)]
mod registry {
    use super::*;
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
        HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_DWORD, REG_SZ,
    };

    fn open_key(subkey: &str, access: u32) -> Option<HKEY> {
        let path = wide(subkey);
        let mut key: HKEY = std::ptr::null_mut();
        let status =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, access, &mut key) };
        if status == ERROR_SUCCESS {
            Some(key)
        } else {
            None
        }
    }

    pub fn set_dword(subkey: &str, name: &str, value: u32) -> bool {
        let Some(key) = open_key(subkey, KEY_SET_VALUE) else {
            return false;
        };
        let name_w = wide(name);
        let bytes = value.to_le_bytes();
        let status = unsafe {
            RegSetValueExW(
                key,
                name_w.as_ptr(),
                0,
                REG_DWORD,
                bytes.as_ptr(),
                bytes.len() as u32,
            )
        };
        unsafe { RegCloseKey(key) };
        status == ERROR_SUCCESS
    }

    pub fn set_string(subkey: &str, name: &str, value: &str) -> bool {
        let Some(key) = open_key(subkey, KEY_SET_VALUE) else {
            return false;
        };
        let name_w = wide(name);
        let data = wide(value);
        let status = unsafe {
            RegSetValueExW(
                key,
                name_w.as_ptr(),
                0,
                REG_SZ,
                data.as_ptr() as *const u8,
                (data.len() * 2) as u32,
            )
        };
        unsafe { RegCloseKey(key) };
        status == ERROR_SUCCESS
    }

    pub fn delete_value(subkey: &str, name: &str) -> bool {
        let Some(key) = open_key(subkey, KEY_SET_VALUE) else {
            return false;
        };
        let name_w = wide(name);
        let status = unsafe { RegDeleteValueW(key, name_w.as_ptr()) };
        unsafe { RegCloseKey(key) };
        status == ERROR_SUCCESS
    }

    pub fn get_dword(subkey: &str, name: &str) -> Option<u32> {
        let key = open_key(subkey, KEY_QUERY_VALUE)?;
        let name_w = wide(name);
        let mut kind = 0u32;
        let mut data = [0u8; 4];
        let mut size = data.len() as u32;
        let status = unsafe {
            RegQueryValueExW(
                key,
                name_w.as_ptr(),
                std::ptr::null(),
                &mut kind,
                data.as_mut_ptr(),
                &mut size,
            )
        };
        unsafe { RegCloseKey(key) };
        if status == ERROR_SUCCESS && size >= 4 {
            Some(u32::from_le_bytes(data))
        } else {
            None
        }
    }

    pub fn get_string(subkey: &str, name: &str) -> Option<String> {
        let key = open_key(subkey, KEY_QUERY_VALUE)?;
        let name_w = wide(name);
        let mut kind = 0u32;
        let mut buffer = [0u8; 1024];
        let mut size = buffer.len() as u32;
        let status = unsafe {
            RegQueryValueExW(
                key,
                name_w.as_ptr(),
                std::ptr::null(),
                &mut kind,
                buffer.as_mut_ptr(),
                &mut size,
            )
        };
        unsafe { RegCloseKey(key) };
        if status != ERROR_SUCCESS || size < 2 {
            return None;
        }
        let units: Vec<u16> = buffer[..(size as usize).min(buffer.len())]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        let text = String::from_utf16_lossy(&units);
        Some(text.trim_end_matches('\0').to_string())
    }

}

/// True when Windows apps use the dark theme.
pub fn is_system_dark() -> bool {
    #[cfg(windows)]
    {
        registry::get_dword(PERSONALIZE, "AppsUseLightTheme")
            .map(|value| value == 0)
            .unwrap_or(true)
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Primary monitor work area in logical points (scaled by the system DPI).
#[cfg(windows)]
pub fn work_area_points() -> Option<(f32, f32, f32, f32)> {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETWORKAREA};

    unsafe {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let ok = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            &mut rect as *mut RECT as *mut c_void,
            0,
        );
        if ok == 0 {
            return None;
        }
        let dpi = GetDpiForSystem();
        let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        Some((
            rect.left as f32 / scale,
            rect.top as f32 / scale,
            (rect.right - rect.left) as f32 / scale,
            (rect.bottom - rect.top) as f32 / scale,
        ))
    }
}

#[cfg(not(windows))]
pub fn work_area_points() -> Option<(f32, f32, f32, f32)> {
    None
}

pub struct WindowFit {
    /// Zoom applied to egui so a design-space canvas fits the monitor.
    pub zoom: f32,
    /// Inner size in native logical points.
    pub size: [f32; 2],
    /// Position in native logical points.
    pub position: Option<[f32; 2]>,
}

/// Scale and centre the fixed phone-shaped window inside the work area.
pub fn fit_window(design_w: f32, design_h: f32) -> WindowFit {
    let mut zoom = 1.0_f32;
    let mut position = None;
    if let Some((work_x, work_y, work_w, work_h)) = work_area_points() {
        let margin = 16.0;
        let fit = ((work_w - margin) / design_w)
            .min((work_h - margin) / design_h)
            .clamp(0.55, 1.0);
        zoom = fit;
        let width = design_w * zoom;
        let height = design_h * zoom;
        position = Some([
            work_x + (work_w - width) * 0.5,
            work_y + (work_h - height) * 0.5,
        ]);
    }
    WindowFit {
        zoom,
        size: [design_w * zoom, design_h * zoom],
        position,
    }
}

/// True when the main window is minimized (iconic) on Windows.
pub fn is_window_minimized(title: &str) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::IsIconic;
        use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;
        let hwnd = FindWindowW(std::ptr::null(), wide(title).as_ptr());
        if hwnd.is_null() {
            return false;
        }
        IsIconic(hwnd) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = title;
        false
    }
}

/// Hide the main window to the tray by moving it off-screen and removing its
/// taskbar button. Actually hiding or minimizing the window makes the OpenGL
/// swap chain spin at full CPU on Windows, so the window stays "visible" to
/// the graphics stack while being parked outside the desktop.
pub fn hide_window(title: &str) {
    #[cfg(windows)]
    unsafe {
        use std::sync::atomic::Ordering;
        use windows_sys::Win32::Foundation::RECT;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            FindWindowW, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, IsIconic,
            SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE, SWP_FRAMECHANGED,
            SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_RESTORE,
            WINDOWPLACEMENT, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
        };
        let hwnd = FindWindowW(std::ptr::null(), wide(title).as_ptr());
        if hwnd.is_null() {
            return;
        }
        let iconic = IsIconic(hwnd) != 0;
        if iconic {
            let mut placement: WINDOWPLACEMENT = std::mem::zeroed();
            placement.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
            if GetWindowPlacement(hwnd, &mut placement) != 0 {
                SAVED_X.store(placement.rcNormalPosition.left, Ordering::SeqCst);
                SAVED_Y.store(placement.rcNormalPosition.top, Ordering::SeqCst);
            }
            ShowWindow(hwnd, SW_RESTORE);
        } else {
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if GetWindowRect(hwnd, &mut rect) != 0 {
                SAVED_X.store(rect.left, Ordering::SeqCst);
                SAVED_Y.store(rect.top, Ordering::SeqCst);
            }
        }
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let new_style = (ex_style | WS_EX_TOOLWINDOW as isize) & !(WS_EX_APPWINDOW as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_style);
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            -32000,
            -32000,
            0,
            0,
            SWP_NOZORDER | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
    #[cfg(not(windows))]
    {
        let _ = title;
    }
}

/// Show and focus the main window after it was parked off-screen.
pub fn show_window(title: &str) {
    #[cfg(windows)]
    unsafe {
        use std::sync::atomic::Ordering;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            FindWindowW, GetWindowLongPtrW, IsIconic, SetForegroundWindow, SetWindowLongPtrW,
            SetWindowPos, ShowWindow, GWL_EXSTYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOSIZE,
            SWP_NOZORDER, SWP_SHOWWINDOW, SW_RESTORE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
        };
        let hwnd = FindWindowW(std::ptr::null(), wide(title).as_ptr());
        if hwnd.is_null() {
            return;
        }
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let new_style = (ex_style | WS_EX_APPWINDOW as isize) & !(WS_EX_TOOLWINDOW as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_style);
        let x = SAVED_X.load(Ordering::SeqCst);
        let y = SAVED_Y.load(Ordering::SeqCst);
        let (x, y) = if x == i32::MIN || y == i32::MIN {
            (0, 0)
        } else {
            (x, y)
        };
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            x,
            y,
            0,
            0,
            SWP_NOZORDER | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
        );
        SetForegroundWindow(hwnd);
    }
    #[cfg(not(windows))]
    {
        let _ = title;
    }
}

/// Ask DWM for Windows 11 style rounded corners on the frameless window.
pub fn enable_round_corners(title: &str) -> bool {
    #[cfg(windows)]
    unsafe {
        use std::ffi::c_void;
        use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
        use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;

        const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
        const DWMWCP_ROUND: i32 = 2;

        let hwnd = FindWindowW(std::ptr::null(), wide(title).as_ptr());
        if hwnd.is_null() {
            return false;
        }
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &DWMWCP_ROUND as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        ) == 0
    }
    #[cfg(not(windows))]
    {
        let _ = title;
        false
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct ProxyBackup {
    enable: Option<u32>,
    server: Option<String>,
    override_list: Option<String>,
}

fn proxy_backup_path(data_dir: &Path) -> PathBuf {
    data_dir.join("proxy-backup.json")
}

fn proxy_server() -> String {
    format!("127.0.0.1:{}", crate::core::HTTP_PORT)
}

#[cfg(windows)]
fn notify_settings_changed() {
    use std::ffi::c_void;
    use windows_sys::Win32::Networking::WinInet::{
        InternetSetOptionW, INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, WM_SETTINGCHANGE};

    let mut settings: Vec<u16> = INTERNET_SETTINGS.encode_utf16().collect();
    settings.push(0);
    let mut result: usize = 0;
    unsafe {
        InternetSetOptionW(
            std::ptr::null(),
            INTERNET_OPTION_SETTINGS_CHANGED,
            std::ptr::null(),
            0,
        );
        InternetSetOptionW(std::ptr::null(), INTERNET_OPTION_REFRESH, std::ptr::null(), 0);
        let _ = SendMessageTimeoutW(
            0xFFFFusize as *mut c_void,
            WM_SETTINGCHANGE,
            0,
            settings.as_ptr() as isize,
            0x0002,
            2000,
            &mut result,
        );
    }
}

/// Is the process running with administrator rights?
pub fn is_admin() -> bool {
    #[cfg(windows)]
    {
        unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Ask for elevation and restart the app (`runas`). Returns true when the
/// elevated copy was launched, so the caller can exit quietly.
pub fn elevate_and_restart() -> bool {
    #[cfg(windows)]
    {
        if std::env::var("AETHER_SKIP_ELEVATION").is_ok() || is_admin() {
            return false;
        }
        let exe = match std::env::current_exe() {
            Ok(path) => path,
            Err(_) => return false,
        };
        let exe_w = wide(&exe.to_string_lossy());
        let verb = wide("runas");
        let params = wide("");
        let result = unsafe {
            windows_sys::Win32::UI::Shell::ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                exe_w.as_ptr(),
                params.as_ptr(),
                std::ptr::null(),
                1,
            )
        };
        result as isize > 32
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Restore the proxy values saved by older versions that used the Windows
/// system proxy. If the user has changed the proxy since then, leave it alone.
pub fn restore_system_proxy(data_dir: &Path) {
    #[cfg(windows)]
    {
        let backup_path = proxy_backup_path(data_dir);
        let Ok(text) = std::fs::read_to_string(&backup_path) else {
            return;
        };
        let backup: ProxyBackup = serde_json::from_str(&text).unwrap_or_default();
        let enabled = registry::get_dword(INTERNET_SETTINGS, "ProxyEnable").unwrap_or(0) != 0;
        let server = registry::get_string(INTERNET_SETTINGS, "ProxyServer").unwrap_or_default();

        if enabled && server == proxy_server() {
            registry::set_dword(INTERNET_SETTINGS, "ProxyEnable", backup.enable.unwrap_or(0));
            match backup.server {
                Some(value) => {
                    registry::set_string(INTERNET_SETTINGS, "ProxyServer", &value);
                }
                None => {
                    registry::delete_value(INTERNET_SETTINGS, "ProxyServer");
                }
            }
            match backup.override_list {
                Some(value) => {
                    registry::set_string(INTERNET_SETTINGS, "ProxyOverride", &value);
                }
                None => {
                    registry::delete_value(INTERNET_SETTINGS, "ProxyOverride");
                }
            }
            notify_settings_changed();
        }
        let _ = std::fs::remove_file(backup_path);
    }
    #[cfg(not(windows))]
    {
        let _ = data_dir;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_keeps_the_phone_aspect() {
        let fit = fit_window(390.0, 748.0);
        assert!(fit.zoom <= 1.0 && fit.zoom >= 0.55);
        let width = fit.size[0] / fit.zoom;
        let height = fit.size[1] / fit.zoom;
        assert!((width - 390.0).abs() < 0.01);
        assert!((height - 748.0).abs() < 0.01);
    }
}
