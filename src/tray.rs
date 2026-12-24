//! Native Windows notification-area icon with a small popup menu.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayState {
    Disconnected = 0,
    Connecting = 1,
    Connected = 2,
    Disconnecting = 3,
}

#[derive(Clone, Copy, Debug)]
pub enum TrayToApp {
    Show,
    Toggle,
    Quit,
}

#[cfg(windows)]
mod platform {
    use std::mem::{size_of, zeroed};
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicIsize, AtomicU32, AtomicU8, Ordering};
    use std::sync::mpsc::{self, Sender};
    use std::sync::{Arc, OnceLock};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    use eframe::egui;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
        NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
        DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowW, GetCursorPos, GetMessageW,
        LoadIconW, PostMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW,
        SetForegroundWindow, ShowWindowAsync, TrackPopupMenu, TranslateMessage, HICON,
        IDI_APPLICATION, MF_SEPARATOR, MF_STRING, MSG, SW_RESTORE, TPM_BOTTOMALIGN,
        TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONDBLCLK,
        WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSEXW,
    };

    use super::{TrayState, TrayToApp};
    use crate::sys::wide;

    const WM_TRAY: u32 = 0x8000 + 1; // WM_APP + 1
    const WM_TRAY_UPDATE: u32 = 0x8000 + 2;
    const TRAY_ICON_ID: u32 = 1;
    const TRAY_ICON_PNG: &[u8] = include_bytes!("../assets/icon-32.png");
    const MENU_OPEN: usize = 1;
    const MENU_TOGGLE: usize = 2;
    const MENU_QUIT: usize = 3;

    static TRAY_STATE: AtomicU8 = AtomicU8::new(TrayState::Disconnected as u8);
    static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
    static TRAY_EVENTS: OnceLock<(Sender<TrayToApp>, egui::Context)> = OnceLock::new();

    pub struct TrayHandle {
        hwnd: Arc<AtomicIsize>,
        join: Option<JoinHandle<()>>,
    }

    impl TrayHandle {
        pub fn spawn(tx: Sender<TrayToApp>, ctx: egui::Context) -> Option<TrayHandle> {
            if TRAY_EVENTS.set((tx, ctx)).is_err() {
                return None;
            }
            TRAY_STATE.store(TrayState::Disconnected as u8, Ordering::SeqCst);

            let hwnd = Arc::new(AtomicIsize::new(0));
            let thread_hwnd = hwnd.clone();
            let (ready_tx, ready_rx) = mpsc::channel::<bool>();
            let join = thread::Builder::new()
                .name("aether-tray".into())
                .spawn(move || run_tray(thread_hwnd, ready_tx))
                .ok()?;

            match ready_rx.recv_timeout(Duration::from_secs(3)) {
                Ok(true) => Some(TrayHandle {
                    hwnd,
                    join: Some(join),
                }),
                _ => {
                    let _ = join.join();
                    None
                }
            }
        }

        pub fn set_state(&self, state: TrayState) {
            TRAY_STATE.store(state as u8, Ordering::SeqCst);
            let hwnd = self.hwnd.load(Ordering::SeqCst);
            if hwnd != 0 {
                unsafe {
                    PostMessageW(hwnd as HWND, WM_TRAY_UPDATE, 0, 0);
                }
            }
        }
    }

    impl Drop for TrayHandle {
        fn drop(&mut self) {
            let hwnd = self.hwnd.load(Ordering::SeqCst);
            if hwnd != 0 {
                unsafe {
                    PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0);
                }
            }
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
        }
    }

    fn run_tray(hwnd_slot: Arc<AtomicIsize>, ready_tx: Sender<bool>) {
        unsafe {
            let taskbar_created = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
            TASKBAR_CREATED.store(taskbar_created, Ordering::SeqCst);

            let hinstance = GetModuleHandleW(null());
            let class_name = wide("AetherVpnTrayWindow");
            let window_name = wide("Aether VPN Tray");

            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: null_mut(),
                hCursor: null_mut(),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: null_mut(),
            };
            if RegisterClassExW(&wc) == 0 {
                let _ = ready_tx.send(false);
                return;
            }

            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                window_name.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                hinstance,
                null(),
            );
            if hwnd.is_null() {
                let _ = ready_tx.send(false);
                return;
            }

            hwnd_slot.store(hwnd as isize, Ordering::SeqCst);
            let added = add_icon(hwnd);
            let _ = ready_tx.send(added);
            if !added {
                DestroyWindow(hwnd);
                hwnd_slot.store(0, Ordering::SeqCst);
                return;
            }

            let mut msg: MSG = zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            hwnd_slot.store(0, Ordering::SeqCst);
        }
    }

    unsafe fn tray_tip(state: TrayState) -> &'static str {
        match state {
            TrayState::Disconnected => "Aether VPN — Not connected",
            TrayState::Connecting => "Aether VPN — Connecting…",
            TrayState::Connected => "Aether VPN — Connected",
            TrayState::Disconnecting => "Aether VPN — Disconnecting…",
        }
    }

    unsafe fn make_nid(hwnd: HWND) -> NOTIFYICONDATAW {
        let mut nid: NOTIFYICONDATAW = zeroed();
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = TRAY_ICON_ID;
        nid
    }

    unsafe fn add_icon(hwnd: HWND) -> bool {
        let mut nid = make_nid(hwnd);
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY;
        nid.hIcon = load_tray_icon();
        set_tip(&mut nid, tray_tip(current_state()));
        Shell_NotifyIconW(NIM_ADD, &nid) != 0
    }

    unsafe fn update_tip(hwnd: HWND) {
        let mut nid = make_nid(hwnd);
        nid.uFlags = NIF_TIP;
        set_tip(&mut nid, tray_tip(current_state()));
        if Shell_NotifyIconW(NIM_MODIFY, &nid) == 0 {
            // Explorer may have restarted; add the icon again.
            add_icon(hwnd);
        }
    }

    unsafe fn remove_icon(hwnd: HWND) {
        let nid = make_nid(hwnd);
        Shell_NotifyIconW(NIM_DELETE, &nid);
    }

    unsafe fn load_tray_icon() -> HICON {
        const LR_DEFAULTCOLOR: u32 = 0;
        let icon = CreateIconFromResourceEx(
            TRAY_ICON_PNG.as_ptr(),
            TRAY_ICON_PNG.len() as u32,
            1,
            0x0003_0000,
            0,
            0,
            LR_DEFAULTCOLOR,
        );
        if !icon.is_null() {
            icon
        } else {
            LoadIconW(null_mut(), IDI_APPLICATION)
        }
    }

    fn current_state() -> TrayState {
        match TRAY_STATE.load(Ordering::SeqCst) {
            1 => TrayState::Connecting,
            2 => TrayState::Connected,
            3 => TrayState::Disconnecting,
            _ => TrayState::Disconnected,
        }
    }

    fn set_tip(nid: &mut NOTIFYICONDATAW, tip: &str) {
        nid.szTip = [0u16; 128];
        for (slot, unit) in nid
            .szTip
            .iter_mut()
            .take(127)
            .zip(tip.encode_utf16())
        {
            *slot = unit;
        }
    }

    fn send_event(event: TrayToApp) {
        if let Some((tx, ctx)) = TRAY_EVENTS.get() {
            let _ = tx.send(event);
            ctx.request_repaint();
        }
    }

    unsafe fn reveal_main_window() {
        let title = wide(crate::APP_NAME);
        let hwnd = FindWindowW(null(), title.as_ptr());
        if !hwnd.is_null() {
            ShowWindowAsync(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
        }
    }

    unsafe fn show_menu(hwnd: HWND) {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let open = wide("Open Aether");
        AppendMenuW(menu, MF_STRING, MENU_OPEN, open.as_ptr());
        let busy = current_state() != TrayState::Disconnected;
        let toggle = wide(if busy { "Disconnect" } else { "Connect" });
        AppendMenuW(menu, MF_STRING, MENU_TOGGLE, toggle.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        let quit = wide("Quit");
        AppendMenuW(menu, MF_STRING, MENU_QUIT, quit.as_ptr());

        let mut point = POINT { x: 0, y: 0 };
        let _ = GetCursorPos(&mut point);
        let _ = SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            point.x,
            point.y,
            0,
            hwnd,
            null(),
        );
        let _ = PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);

        let event = match chosen as usize {
            MENU_OPEN => Some(TrayToApp::Show),
            MENU_TOGGLE => Some(TrayToApp::Toggle),
            MENU_QUIT => Some(TrayToApp::Quit),
            _ => None,
        };
        if let Some(event) = event {
            reveal_main_window();
            send_event(event);
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let taskbar_created = TASKBAR_CREATED.load(Ordering::SeqCst);
        if taskbar_created != 0 && msg == taskbar_created {
            add_icon(hwnd);
            return 0;
        }
        match msg {
            WM_TRAY => {
                let mouse_message = (lparam & 0xFFFF) as u32;
                match mouse_message {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                        reveal_main_window();
                        send_event(TrayToApp::Show);
                    }
                    WM_RBUTTONUP => show_menu(hwnd),
                    WM_CONTEXTMENU => show_menu(hwnd),
                    _ => {}
                }
                0
            }
            WM_TRAY_UPDATE => {
                update_tip(hwnd);
                0
            }
            WM_CLOSE => {
                remove_icon(hwnd);
                DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

}

#[cfg(not(windows))]
mod platform {
    use eframe::egui;

    use super::{TrayState, TrayToApp};

    pub struct TrayHandle;

    impl TrayHandle {
        pub fn spawn(
            _tx: std::sync::mpsc::Sender<TrayToApp>,
            _ctx: egui::Context,
        ) -> Option<TrayHandle> {
            None
        }

        pub fn set_state(&self, _state: TrayState) {}
    }
}

pub use platform::TrayHandle;
