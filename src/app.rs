//! Single-page phone-style interface for Aether VPN.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Id, Painter, Pos2, Rect, Sense, Shape, Stroke, Vec2,
    ViewportCommand,
};

use crate::core::{self, ConnectConfig, CoreEvent, Session};
use crate::settings::{Appearance, IpMode, Noize, Paths, Protocol, ScanMode, Settings};
use crate::theme::{self, Palette};
use crate::tray::{TrayHandle, TrayState, TrayToApp};
use crate::{APP_NAME, DESIGN_H, DESIGN_W, VERSION};

#[cfg(windows)]
use webbrowser;

const HERO_Y: f32 = 56.0;
const HERO_H: f32 = 220.0;
const OPTIONS_Y: f32 = 288.0;
const OPTIONS_H: f32 = 260.0;
const ROWS_Y: f32 = 322.0;
const ROW_H: f32 = 29.0;

fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
    Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1))
}

fn hero_rect() -> Rect {
    rect(20.0, HERO_Y, 370.0, HERO_Y + HERO_H)
}

fn options_rect() -> Rect {
    rect(20.0, OPTIONS_Y, 370.0, OPTIONS_Y + OPTIONS_H)
}

fn btn_min_rect() -> Rect {
    rect(310.0, 13.0, 338.0, 41.0)
}

fn btn_close_rect() -> Rect {
    rect(344.0, 13.0, 372.0, 41.0)
}

fn exit_confirm_rect() -> Rect {
    rect(45.0, 190.0, 345.0, 378.0)
}

fn exit_cancel_rect() -> Rect {
    rect(71.0, 322.0, 187.0, 356.0)
}

fn exit_accept_rect() -> Rect {
    rect(203.0, 322.0, 319.0, 356.0)
}

fn github_rect() -> Rect {
    rect(276.0, 13.0, 304.0, 41.0)
}

/// Draws the official GitHub Invertocat mark from the embedded white PNG,
/// tinted with `color`, so it renders identically on desktop and Android.
fn draw_github_icon(
    painter: &Painter,
    texture: egui::TextureId,
    center: Pos2,
    size: f32,
    color: Color32,
) {
    // The official mark is 98x96, so keep its natural aspect ratio.
    let size = Vec2::new(size * (98.0 / 96.0), size);
    painter.image(
        texture,
        Rect::from_center_size(center, size),
        Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
        color,
    );
}

fn power_rect() -> Rect {
    rect(145.0, 83.0, 245.0, 183.0)
}

fn row_rect(index: usize) -> Rect {
    let y0 = ROWS_Y + index as f32 * ROW_H;
    rect(30.0, y0, 360.0, y0 + ROW_H)
}

fn toggle_rect(index: usize) -> Rect {
    let cy = row_rect(index).center().y;
    rect(324.0, cy - 9.0, 356.0, cy + 9.0)
}

fn appearance_seg_rect(index: usize) -> Rect {
    let cy = row_rect(5).center().y;
    let seg_w = 164.0 / 3.0;
    let x0 = 192.0 + index as f32 * seg_w;
    rect(x0, cy - 9.0, x0 + seg_w, cy + 9.0)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConnState {
    Disconnected,
    Connecting,
    Connected,
    Disconnecting,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MenuKind {
    Protocol,
    Scan,
    Ip,
    Noize,
}

impl MenuKind {
    fn row(self) -> usize {
        match self {
            MenuKind::Protocol => 0,
            MenuKind::Scan => 1,
            MenuKind::Ip => 2,
            MenuKind::Noize => 3,
        }
    }
}

fn menu_labels(kind: MenuKind) -> &'static [&'static str] {
    match kind {
        MenuKind::Protocol => &["WireGuard", "MASQUE", "Gool", "MIM"],
        MenuKind::Scan => &["Turbo", "Balanced", "Thorough", "Verified", "Ironclad"],
        MenuKind::Ip => &["IPv4", "IPv6", "Dual"],
        MenuKind::Noize => &["Auto", "Off", "Light", "Balanced", "Firewall", "GFW", "Aggressive"],
    }
}

fn popup_rect(kind: MenuKind) -> Rect {
    let count = menu_labels(kind).len() as f32;
    let height = 8.0 + count * 28.0;
    let row = row_rect(kind.row());
    let below = row.max.y + 4.0;
    let y0 = if below + height > DESIGN_H - 8.0 {
        row.min.y - 4.0 - height
    } else {
        below
    };
    rect(174.0, y0, 358.0, y0 + height)
}

fn popup_item_rect(popup: Rect, index: usize) -> Rect {
    let y0 = popup.min.y + 4.0 + index as f32 * 28.0;
    rect(popup.min.x + 4.0, y0, popup.max.x - 4.0, y0 + 28.0)
}

fn hover_at(pointer: Option<Pos2>, target: Rect) -> bool {
    pointer.map(|pos| target.contains(pos)).unwrap_or(false)
}

fn shorten(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}…", collected.trim_end())
    } else {
        collected
    }
}

/// Paints a ring arc with round caps. A non-zero `wave_amp` turns the arc
/// into a smooth wave that travels with `wave_phase`.
#[allow(clippy::too_many_arguments)]
fn paint_ring_arc(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    start_deg: f32,
    sweep_deg: f32,
    width: f32,
    color: Color32,
    wave_amp: f32,
    wave_freq: f32,
    wave_phase: f32,
) {
    if sweep_deg.abs() < 0.05 {
        return;
    }
    // A full round ring is drawn as a true circle, which has no seam.
    if sweep_deg.abs() >= 359.0 && wave_amp.abs() < 0.05 {
        painter.circle_stroke(center, radius, Stroke::new(width, color));
        return;
    }
    // A wavy full ring overlaps its start a little so the seam is closed.
    let sweep_deg = if sweep_deg.abs() >= 359.0 {
        sweep_deg.signum() * 367.0
    } else {
        sweep_deg
    };
    let steps = ((sweep_deg.abs() / 360.0) * 160.0).ceil().max(16.0) as usize;
    let start = start_deg.to_radians();
    let sweep = sweep_deg.to_radians();
    let mut points = Vec::with_capacity(steps + 1);
    for index in 0..=steps {
        let angle = start + sweep * (index as f32 / steps as f32);
        let r = radius + wave_amp * (angle * wave_freq + wave_phase).sin();
        points.push(Pos2::new(
            center.x + r * angle.cos(),
            center.y + r * angle.sin(),
        ));
    }
    let last_index = points.len() - 1;
    let first = points[0];
    let last = points[last_index];
    painter.add(Shape::line(points, Stroke::new(width, color)));
    // Round caps close the arc. Skip them on a full ring so they do not
    // bunch up into a visible dot at the seam.
    if sweep_deg.abs() < 359.0 {
        let cap = width * 0.5;
        painter.circle_filled(first, cap, color);
        painter.circle_filled(last, cap, color);
    }
}

struct Ripple {
    start: Instant,
}

fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

pub struct App {
    paths: Paths,
    settings: Settings,
    zoom: f32,
    startup_error: Option<String>,
    state: ConnState,
    state_since: Instant,
    pulse_at: Option<Instant>,
    ripples: Vec<Ripple>,
    stage: String,
    error_text: Option<String>,
    session: Option<Session>,
    events_tx: Sender<CoreEvent>,
    events_rx: Receiver<CoreEvent>,
    rates: (f64, f64),
    connected_at: Option<Instant>,
    open_menu: Option<MenuKind>,
    confirm_exit: bool,
    tray: Option<TrayHandle>,
    tray_rx: Receiver<TrayToApp>,
    effective_dark: bool,
    system_dark: bool,
    last_theme_check: Instant,
    frames: u64,
    corners_done: bool,
    quitting: bool,
    hidden: bool,
    gui_visible: Arc<AtomicBool>,
    logo: egui::TextureHandle,
    github: egui::TextureHandle,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        paths: Paths,
        zoom: f32,
        startup_error: Option<String>,
    ) -> App {
        let settings = Settings::load(&paths.data_dir);
        let system_dark = crate::sys::is_system_dark();
        let effective_dark = match settings.appearance {
            Appearance::System => system_dark,
            Appearance::Dark => true,
            Appearance::Light => false,
        };

        let ctx = &cc.egui_ctx;
        ctx.options_mut(|options| options.zoom_with_keyboard = false);
        ctx.set_zoom_factor(zoom);
        theme::apply(ctx, effective_dark);

        let icon = image::load_from_memory(include_bytes!("../assets/icon.png"))
            .expect("embedded app icon")
            .to_rgba8();
        let logo_size = [icon.width() as usize, icon.height() as usize];
        let color_image = egui::ColorImage::from_rgba_unmultiplied(logo_size, icon.as_raw());
        let logo = ctx.load_texture("aether-logo", color_image, egui::TextureOptions::LINEAR);

        let github_icon = image::load_from_memory(include_bytes!("../assets/github.png"))
            .expect("embedded github icon")
            .to_rgba8();
        let github_size = [github_icon.width() as usize, github_icon.height() as usize];
        let github_image =
            egui::ColorImage::from_rgba_unmultiplied(github_size, github_icon.as_raw());
        let github = ctx.load_texture("github-mark", github_image, egui::TextureOptions::LINEAR);

        let (events_tx, events_rx) = mpsc::channel();
        let (tray_tx, tray_rx) = mpsc::channel();
        let tray = TrayHandle::spawn(tray_tx, ctx.clone());
        let gui_visible = Arc::new(AtomicBool::new(true));

        App {
            paths,
            settings,
            zoom,
            startup_error,
            state: ConnState::Disconnected,
            state_since: Instant::now(),
            pulse_at: None,
            ripples: Vec::new(),
            stage: String::new(),
            error_text: None,
            session: None,
            events_tx,
            events_rx,
            rates: (0.0, 0.0),
            connected_at: None,
            open_menu: None,
            confirm_exit: false,
            tray,
            tray_rx,
            effective_dark,
            system_dark,
            last_theme_check: Instant::now(),
            frames: 0,
            corners_done: false,
            quitting: false,
            hidden: false,
            gui_visible,
            logo,
            github,
        }
    }

    fn persist_settings(&self) {
        self.settings.save(&self.paths.data_dir);
    }

    fn set_state(&mut self, state: ConnState) {
        if self.state != state {
            self.state = state;
            self.state_since = Instant::now();
        }
    }

    fn options_locked(&self) -> bool {
        self.state != ConnState::Disconnected
    }

    fn sync_tray(&self, state: TrayState) {
        if let Some(tray) = &self.tray {
            tray.set_state(state);
        }
    }

    fn sync_theme(&mut self, ctx: &egui::Context) {
        let dark = match self.settings.appearance {
            Appearance::System => {
                self.system_dark = crate::sys::is_system_dark();
                self.system_dark
            }
            Appearance::Dark => true,
            Appearance::Light => false,
        };
        if dark != self.effective_dark {
            self.effective_dark = dark;
            ctx.set_zoom_factor(self.zoom);
            theme::apply(ctx, dark);
        }
    }

    fn set_appearance(&mut self, ctx: &egui::Context, mode: Appearance) {
        if self.settings.appearance == mode {
            return;
        }
        self.settings.appearance = mode;
        self.persist_settings();
        self.sync_theme(ctx);
    }

    fn current_index(&self, kind: MenuKind) -> usize {
        match kind {
            MenuKind::Protocol => Protocol::ALL
                .iter()
                .position(|value| *value == self.settings.protocol)
                .unwrap_or(0),
            MenuKind::Scan => ScanMode::ALL
                .iter()
                .position(|value| *value == self.settings.scan)
                .unwrap_or(0),
            MenuKind::Ip => IpMode::ALL
                .iter()
                .position(|value| *value == self.settings.ip)
                .unwrap_or(0),
            MenuKind::Noize => Noize::ALL
                .iter()
                .position(|value| *value == self.settings.noize)
                .unwrap_or(0),
        }
    }

    fn apply_menu_choice(&mut self, kind: MenuKind, index: usize) {
        match kind {
            MenuKind::Protocol => {
                if let Some(value) = Protocol::ALL.get(index) {
                    self.settings.protocol = *value;
                }
            }
            MenuKind::Scan => {
                if let Some(value) = ScanMode::ALL.get(index) {
                    self.settings.scan = *value;
                }
            }
            MenuKind::Ip => {
                if let Some(value) = IpMode::ALL.get(index) {
                    self.settings.ip = *value;
                }
            }
            MenuKind::Noize => {
                if let Some(value) = Noize::ALL.get(index) {
                    self.settings.noize = *value;
                }
            }
        }
        self.persist_settings();
    }

    fn start_connect(&mut self, ctx: &egui::Context) {
        if let Some(error) = self.startup_error.clone() {
            self.error_text = Some(error);
            return;
        }
        if !self.paths.exe_path().is_file() {
            self.error_text = Some("Aether core is missing from the assets folder.".into());
            return;
        }
        if !self.paths.assets_dir.join("sing-box.exe").is_file()
            || !self.paths.assets_dir.join("wintun.dll").is_file()
        {
            self.error_text = Some("Tunnel engine files are missing from the assets folder.".into());
            return;
        }

        self.error_text = None;
        self.open_menu = None;
        self.stage = "Starting Aether…".into();
        self.set_state(ConnState::Connecting);
        self.rates = (0.0, 0.0);
        self.connected_at = None;
        self.sync_tray(TrayState::Connecting);

        let config = ConnectConfig {
            exe: self.paths.exe_path(),
            config: self.paths.config_path(),
            log_path: self.paths.log_path(),
            data_dir: self.paths.data_dir.clone(),
            assets_dir: self.paths.assets_dir.clone(),
            settings: self.settings.clone(),
        };
        self.session = Some(Session::start(
            config,
            self.events_tx.clone(),
            ctx.clone(),
            self.gui_visible.clone(),
        ));
    }

    fn request_disconnect(&mut self) {
        if let Some(session) = &self.session {
            session.cancel();
            self.set_state(ConnState::Disconnecting);
            self.stage = "Disconnecting…".into();
            self.open_menu = None;
            self.sync_tray(TrayState::Disconnecting);
        } else {
            self.set_state(ConnState::Disconnected);
            self.sync_tray(TrayState::Disconnected);
        }
    }

    fn toggle_connection(&mut self, ctx: &egui::Context) {
        if self.state == ConnState::Disconnecting {
            return;
        }
        self.pulse_at = Some(Instant::now());
        self.ripples.push(Ripple {
            start: Instant::now(),
        });
        if self.ripples.len() > 4 {
            self.ripples.remove(0);
        }
        match self.state {
            ConnState::Disconnected => self.start_connect(ctx),
            ConnState::Connecting | ConnState::Connected => self.request_disconnect(),
            ConnState::Disconnecting => {}
        }
    }

    fn handle_core_event(&mut self, event: CoreEvent, ctx: &egui::Context) {
        match event {
            CoreEvent::Stage(stage) => {
                if self.state == ConnState::Connecting {
                    self.stage = stage;
                }
            }
            CoreEvent::Connected => {
                self.set_state(ConnState::Connected);
                self.connected_at = Some(Instant::now());
                self.error_text = None;
                self.rates = (0.0, 0.0);
                self.sync_tray(TrayState::Connected);
            }
            CoreEvent::Stats {
                down_bps,
                up_bps,
                ..
            } => {
                if self.state == ConnState::Connected {
                    self.rates = (down_bps, up_bps);
                }
            }
            CoreEvent::Stopped { error } => {
                if let Some(mut session) = self.session.take() {
                    session.join();
                }
                self.set_state(ConnState::Disconnected);
                self.rates = (0.0, 0.0);
                self.connected_at = None;
                if let Some(message) = error {
                    if !self.quitting {
                        self.error_text = Some(shorten(&message, 120));
                    }
                }
                self.sync_tray(TrayState::Disconnected);
                if self.quitting {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
    }

    fn handle_tray_event(&mut self, ctx: &egui::Context, event: TrayToApp) {
        match event {
            TrayToApp::Show => self.show_window(ctx),
            TrayToApp::Toggle => {
                self.show_window(ctx);
                self.toggle_connection(ctx);
            }
            TrayToApp::Quit => self.request_exit(ctx),
        }
    }

    fn hide_to_tray(&mut self, _ctx: &egui::Context) {
        self.open_menu = None;
        self.confirm_exit = false;
        self.hidden = true;
        self.gui_visible.store(false, Ordering::SeqCst);
        crate::sys::hide_window(APP_NAME);
    }

    fn show_window(&mut self, ctx: &egui::Context) {
        self.hidden = false;
        self.gui_visible.store(true, Ordering::SeqCst);
        self.open_menu = None;
        crate::sys::show_window(APP_NAME);
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        self.system_dark = crate::sys::is_system_dark();
        self.sync_theme(ctx);
        self.last_theme_check = Instant::now();
    }

    fn cleanup_core(&mut self) {
        if let Some(session) = self.session.as_ref() {
            session.cancel();
        }
        if let Some(mut session) = self.session.take() {
            session.join();
        }
        self.tray = None;
    }

    fn begin_quit(&mut self, ctx: &egui::Context) {
        if self.quitting {
            return;
        }
        self.quitting = true;
        self.cleanup_core();
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// Ask the user to confirm before exiting. Opens the in-app popup and
    /// brings the main window back if it was parked in the tray.
    fn request_exit(&mut self, ctx: &egui::Context) {
        if self.quitting {
            return;
        }
        if self.hidden {
            self.show_window(ctx);
        }
        self.open_menu = None;
        self.confirm_exit = true;
        ctx.request_repaint();
    }

    fn pointer_over_popup(&self, pointer: Option<Pos2>) -> bool {
        match (self.open_menu, pointer) {
            (Some(kind), Some(pos)) => popup_rect(kind).contains(pos),
            _ => false,
        }
    }

    fn handle_pointer_click(&mut self, ctx: &egui::Context, pos: Pos2) {
        if self.confirm_exit {
            if exit_accept_rect().contains(pos) {
                self.confirm_exit = false;
                self.begin_quit(ctx);
            } else if exit_cancel_rect().contains(pos)
                || !exit_confirm_rect().contains(pos)
            {
                self.confirm_exit = false;
            }
            return;
        }

        if let Some(kind) = self.open_menu {
            let popup = popup_rect(kind);
            let mut chosen = None;
            for index in 0..menu_labels(kind).len() {
                if popup_item_rect(popup, index).contains(pos) {
                    chosen = Some(index);
                    break;
                }
            }
            if let Some(index) = chosen {
                self.apply_menu_choice(kind, index);
            }
            self.open_menu = None;
            return;
        }

        if btn_min_rect().contains(pos) {
            self.hide_to_tray(ctx);
            return;
        }
        if btn_close_rect().contains(pos) {
            self.request_exit(ctx);
            return;
        }
        if github_rect().contains(pos) {
            let _ = webbrowser::open("https://github.com/cptmehdi/aethertunnel");
            return;
        }
        if self.state != ConnState::Disconnecting && power_rect().contains(pos) {
            self.toggle_connection(ctx);
            return;
        }

        for (index, mode) in Appearance::ALL.iter().enumerate() {
            if appearance_seg_rect(index).contains(pos) {
                self.set_appearance(ctx, *mode);
                return;
            }
        }

        if self.options_locked() {
            return;
        }

        for row in 0..6 {
            if row_rect(row).contains(pos) {
                match row {
                    0 => self.open_menu = Some(MenuKind::Protocol),
                    1 => self.open_menu = Some(MenuKind::Scan),
                    2 => self.open_menu = Some(MenuKind::Ip),
                    3 => self.open_menu = Some(MenuKind::Noize),
                    4 => {
                        self.settings.quick_reconnect = !self.settings.quick_reconnect;
                        self.persist_settings();
                    }
                    _ => {}
                }
                return;
            }
        }
    }

    fn draw_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.allocate_exact_size(Vec2::new(DESIGN_W, DESIGN_H), Sense::hover());
        let pointer = ctx.pointer_interact_pos();
        if ctx.input(|input| input.pointer.primary_clicked()) {
            if let Some(pos) = pointer {
                self.handle_pointer_click(ctx, pos);
            }
        }
        if self.confirm_exit && ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.confirm_exit = false;
        }
        if self.quitting {
            return;
        }

        let painter = ui.painter().clone();
        let c = theme::palette(self.effective_dark);
        painter.rect_filled(
            Rect::from_min_size(Pos2::ZERO, Vec2::new(DESIGN_W, DESIGN_H)),
            0.0,
            c.window,
        );

        let drag = ui.interact(
            rect(0.0, 0.0, 304.0, HERO_Y),
            Id::new("title-drag"),
            Sense::click_and_drag(),
        );
        if drag.drag_started() && !self.confirm_exit {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }

        let page_pointer = if self.confirm_exit || self.pointer_over_popup(pointer) {
            None
        } else {
            pointer
        };

        self.draw_header(&painter, &c, page_pointer, ctx);
        self.draw_hero(&painter, &c, page_pointer, ctx);
        self.draw_options(&painter, &c, page_pointer, ctx);
        if let Some(kind) = self.open_menu {
            self.draw_popup(&painter, &c, kind, pointer, ctx);
        }
        if self.confirm_exit {
            self.draw_exit_confirm(&painter, &c, pointer, ctx);
        }
    }

    fn draw_header(
        &self,
        painter: &Painter,
        c: &Palette,
        pointer: Option<Pos2>,
        ctx: &egui::Context,
    ) {
        let logo_rect = rect(20.0, 13.0, 50.0, 43.0);
        painter.image(
            self.logo.id(),
            logo_rect,
            Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        let title_font = theme::medium(13.0);
        theme::paint_tracked(
            painter,
            Pos2::new(58.0, 22.0),
            Align2::LEFT_CENTER,
            "AETHER",
            title_font.clone(),
            c.text,
            2.6,
        );
        let title_w = theme::tracked_width(painter, "AETHER", title_font, 2.6);
        let badge_text = format!("v{}", VERSION);
        let badge_font = theme::medium(7.6);
        let badge_w = theme::text_width(painter, &badge_text, badge_font.clone()) + 10.0;
        let badge_h = 14.0;
        let badge_x = 58.0 + title_w + 7.0;
        let badge_rect = rect(
            badge_x,
            22.0 - badge_h * 0.5,
            badge_x + badge_w,
            22.0 + badge_h * 0.5,
        );
        painter.rect(
            badge_rect,
            4.0,
            theme::with_alpha(c.card_hi, 170),
            Stroke::new(1.0_f32, c.border),
        );
        painter.text(
            badge_rect.center(),
            Align2::CENTER_CENTER,
            badge_text,
            badge_font,
            c.muted,
        );
        theme::paint_tracked(
            painter,
            Pos2::new(58.0, 37.0),
            Align2::LEFT_CENTER,
            "PRIVATE TUNNEL",
            theme::regular(7.0),
            c.muted,
            1.3,
        );

        for (name, target, is_close) in [
            ("header-min", btn_min_rect(), false),
            ("header-close", btn_close_rect(), true),
        ] {
            let hovered = hover_at(pointer, target);
            let t = ctx.animate_bool_with_time(Id::new(name), hovered, 0.10);
            if t > 0.01 {
                let fill = if is_close {
                    theme::with_alpha(c.danger, (38.0 * t) as u8)
                } else {
                    theme::with_alpha(c.card_hi, (235.0 * t) as u8)
                };
                painter.rect(target, 9.0, fill, Stroke::NONE);
            }
            let color = if is_close && hovered {
                c.danger
            } else if hovered {
                c.text
            } else {
                c.muted
            };
            let center = target.center();
            if is_close {
                let d = 4.2;
                painter.line_segment(
                    [
                        Pos2::new(center.x - d, center.y - d),
                        Pos2::new(center.x + d, center.y + d),
                    ],
                    Stroke::new(1.5_f32, color),
                );
                painter.line_segment(
                    [
                        Pos2::new(center.x + d, center.y - d),
                        Pos2::new(center.x - d, center.y + d),
                    ],
                    Stroke::new(1.5_f32, color),
                );
            } else {
                painter.line_segment(
                    [
                        Pos2::new(center.x - 5.0, center.y),
                        Pos2::new(center.x + 5.0, center.y),
                    ],
                    Stroke::new(1.5_f32, color),
                );
            }
            if hovered {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
        }

        let github_hovered = hover_at(pointer, github_rect());
        let g = ctx.animate_bool_with_time(Id::new("header-github"), github_hovered, 0.10);
        if g > 0.01 {
            painter.rect(github_rect(), 9.0, theme::with_alpha(c.card_hi, (235.0 * g) as u8), Stroke::NONE);
        }
        let gc = if github_hovered { c.text } else { c.muted };
        let rect = github_rect();
        draw_github_icon(painter, self.github.id(), rect.center(), 18.0, gc);
        if github_hovered {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
    }

    fn draw_hero(
        &self,
        painter: &Painter,
        c: &Palette,
        pointer: Option<Pos2>,
        ctx: &egui::Context,
    ) {
        const RING_R: f32 = 41.0;
        const RING_W: f32 = 3.8;
        const ARC_SWEEP: f32 = 360.0;
        const WAVE_AMP: f32 = 3.0;
        const WAVE_FREQ: f32 = 5.0;

        painter.rect(
            hero_rect(),
            26.0,
            c.hero,
            Stroke::new(1.0_f32, c.hero_border),
        );

        let has_error = self.state == ConnState::Disconnected && self.error_text.is_some();
        let (status, dot_color, status_color) = match self.state {
            ConnState::Disconnected => {
                if has_error {
                    ("CONNECTION FAILED", c.danger, c.danger)
                } else {
                    ("READY TO CONNECT", c.accent, c.hero_muted)
                }
            }
            ConnState::Connecting => ("CONNECTING", c.warn, c.warn),
            ConnState::Connected => ("CONNECTED", c.ok, c.ok),
            ConnState::Disconnecting => ("DISCONNECTING", c.warn, c.warn),
        };

        let time = ctx.input(|input| input.time);
        let animated = matches!(
            self.state,
            ConnState::Connecting | ConnState::Disconnecting
        );
        let dot_alpha = if animated {
            let pulse = ((time * 4.0).sin() * 0.5 + 0.5) as f32;
            (150.0 + 105.0 * pulse) as u8
        } else {
            255
        };
        let dot_center = Pos2::new(43.0, 78.0);
        painter.circle_filled(dot_center, 3.0, theme::with_alpha(dot_color, dot_alpha));
        if self.state != ConnState::Disconnected {
            painter.circle_stroke(
                dot_center,
                5.5,
                Stroke::new(1.0_f32, theme::with_alpha(dot_color, 70)),
            );
        }
        theme::paint_tracked(
            painter,
            Pos2::new(53.0, 78.0),
            Align2::LEFT_CENTER,
            status,
            theme::medium(8.6),
            status_color,
            1.6,
        );

        let chip_text = format!(
            "{} · {}",
            self.settings.protocol.short_label(),
            self.settings.ip.short_label()
        );
        let chip_font = theme::medium(7.2);
        let chip_width = theme::tracked_width(painter, &chip_text, chip_font.clone(), 1.0) + 18.0;
        let chip = rect(354.0 - chip_width, 68.0, 354.0, 88.0);
        painter.rect(
            chip,
            10.0,
            theme::with_alpha(c.hero_hi, 205),
            Stroke::new(1.0_f32, c.hero_border),
        );
        theme::paint_tracked(
            painter,
            Pos2::new(chip.max.x - 9.0, 78.0),
            Align2::RIGHT_CENTER,
            &chip_text,
            chip_font,
            c.hero_muted,
            1.0,
        );

        let center = Pos2::new(195.0, 133.0);
        let power_enabled = self.state != ConnState::Disconnecting;
        let power_hover = power_enabled && hover_at(pointer, power_rect());
        let power_t = ctx.animate_bool_with_time(Id::new("power-hover"), power_hover, 0.14);
        let on_t = ctx.animate_bool_with_time(
            Id::new("power-on"),
            self.state == ConnState::Connected,
            0.40,
        );
        // Bright violet arc on a thin violet ring, like the reference.
        let ring_hue = if c.dark {
            Color32::from_rgb(0xB4, 0xA5, 0xFF)
        } else {
            Color32::from_rgb(0x56, 0x43, 0x9E)
        };
        let arc_color = if self.state == ConnState::Disconnected && has_error {
            c.danger
        } else {
            ring_hue
        };

        // Soft scale bump for 0.32 s after every tap.
        let press = self
            .pulse_at
            .map(|at| {
                let t = (at.elapsed().as_secs_f32() / 0.32).clamp(0.0, 1.0);
                (t * std::f32::consts::PI).sin() * (1.0 - t * 0.6)
            })
            .unwrap_or(0.0);

        // One sharp ripple ring leaves the button on each tap.
        for ripple in &self.ripples {
            let t = (ripple.start.elapsed().as_secs_f32() / 0.62).clamp(0.0, 1.0);
            if t >= 1.0 {
                continue;
            }
            let eased = ease_out_cubic(t);
            let radius = RING_R + 3.0 + 25.0 * eased;
            let alpha = ((1.0 - t) * (1.0 - t) * 170.0) as u8;
            painter.circle_stroke(
                center,
                radius,
                Stroke::new(
                    2.2_f32 * (1.0 - t) + 0.6,
                    theme::with_alpha(arc_color, alpha),
                ),
            );
        }

        let since_state = self.state_since.elapsed().as_secs_f32();
        match self.state {
            ConnState::Disconnected => {
                let grow = ease_out_cubic(since_state / 0.42);
                paint_ring_arc(
                    painter,
                    center,
                    RING_R,
                    -90.0,
                    ARC_SWEEP * grow,
                    RING_W,
                    arc_color,
                    0.0,
                    WAVE_FREQ,
                    0.0,
                );
            }
            ConnState::Connecting | ConnState::Disconnecting => {
                let (morph_speed, wave_speed, min_amp) = if self.state == ConnState::Connecting {
                    (0.55_f64, 10.5_f64, 0.62_f32)
                } else {
                    (0.45, 8.0, 0.50)
                };
                // Breathe the wave depth but never flatten the ring: it must
                // keep moving the whole time until the connection is ready.
                let m = (0.5 - 0.5 * (time * morph_speed * std::f64::consts::TAU).cos()) as f32;
                let smooth = m * m * (3.0 - 2.0 * m);
                let amp = WAVE_AMP * (min_amp + (1.0 - min_amp) * smooth);
                // The wave travels around the ring without a pause or reset.
                let phase = -(time * wave_speed) as f32;
                paint_ring_arc(
                    painter,
                    center,
                    RING_R,
                    -90.0,
                    ARC_SWEEP,
                    RING_W,
                    arc_color,
                    amp,
                    WAVE_FREQ,
                    phase,
                );
            }
            ConnState::Connected => {
                let grow = ease_out_cubic(since_state / 0.42);
                paint_ring_arc(
                    painter,
                    center,
                    RING_R,
                    -90.0,
                    ARC_SWEEP * grow,
                    RING_W,
                    arc_color,
                    0.0,
                    WAVE_FREQ,
                    0.0,
                );
            }
        }

        let inner_radius = 33.0 * (1.0 + 0.07 * press + 0.025 * power_t);
        let base_inner = theme::mix(c.hero_hi, c.hero_text, 0.03 + 0.05 * power_t);
        let inner = theme::mix(base_inner, c.ok, 0.16 * on_t);
        let inner_border = theme::mix(c.hero_border, c.ok, 0.55 * on_t);
        painter.circle(
            center,
            inner_radius,
            inner,
            Stroke::new(1.0_f32, theme::with_alpha(inner_border, 225)),
        );
        let glyph_color = if power_enabled {
            c.hero_text
        } else {
            c.hero_muted
        };
        let glyph_scale = 1.0 + 0.10 * press;
        paint_ring_arc(
            painter,
            Pos2::new(center.x, center.y + 1.5),
            11.0 * glyph_scale,
            -55.0,
            290.0,
            2.2_f32,
            glyph_color,
            0.0,
            1.0,
            0.0,
        );
        let glyph_top = center.y + 1.5 - 13.0 * glyph_scale;
        let glyph_bottom = center.y + 1.5 - 2.0 * glyph_scale;
        painter.line_segment(
            [
                Pos2::new(center.x, glyph_top),
                Pos2::new(center.x, glyph_bottom),
            ],
            Stroke::new(2.2_f32, glyph_color),
        );
        if power_hover {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }

        let hint_y = 191.0;
        match self.state {
            ConnState::Disconnected => {
                if let Some(error) = &self.error_text {
                    theme::paint_wrapped_centered(
                        painter,
                        195.0,
                        hint_y,
                        &shorten(error, 112),
                        theme::regular(9.2),
                        c.danger,
                        292.0,
                    );
                } else {
                    painter.text(
                        Pos2::new(195.0, hint_y),
                        Align2::CENTER_CENTER,
                        "Tap to connect",
                        theme::regular(9.6),
                        c.hero_muted,
                    );
                }
            }
            ConnState::Connecting => {
                let hint = if self.stage.is_empty() {
                    "Starting Aether…"
                } else {
                    self.stage.as_str()
                };
                painter.text(
                    Pos2::new(195.0, hint_y),
                    Align2::CENTER_CENTER,
                    hint,
                    theme::regular(9.6),
                    c.hero_muted,
                );
            }
            ConnState::Connected => {
                let secs = self
                    .connected_at
                    .map(|started| started.elapsed().as_secs())
                    .unwrap_or(0);
                let hint = format!("Tunnel active · {}", core::format_uptime(secs));
                painter.text(
                    Pos2::new(195.0, hint_y),
                    Align2::CENTER_CENTER,
                    hint,
                    theme::regular(9.6),
                    c.hero_muted,
                );
            }
            ConnState::Disconnecting => {
                painter.text(
                    Pos2::new(195.0, hint_y),
                    Align2::CENTER_CENTER,
                    "Closing the tunnel…",
                    theme::regular(9.6),
                    c.hero_muted,
                );
            }
        }

        let value_y = 227.0;
        let label_y = 250.0;
        paint_rate(
            painter,
            115.5,
            value_y,
            self.rates.0,
            c.chart_down,
            c.hero_muted,
        );
        paint_rate(
            painter,
            274.5,
            value_y,
            self.rates.1,
            c.chart_up,
            c.hero_muted,
        );
        theme::paint_tracked(
            painter,
            Pos2::new(115.5, label_y),
            Align2::CENTER_CENTER,
            "DOWNLOAD",
            theme::medium(7.6),
            c.hero_muted,
            1.5,
        );
        theme::paint_tracked(
            painter,
            Pos2::new(274.5, label_y),
            Align2::CENTER_CENTER,
            "UPLOAD",
            theme::medium(7.6),
            c.hero_muted,
            1.5,
        );
        painter.line_segment(
            [
                Pos2::new(195.0, 213.0),
                Pos2::new(195.0, 259.0),
            ],
            Stroke::new(1.0_f32, theme::with_alpha(c.hero_border, 160)),
        );
    }

    fn draw_options(
        &self,
        painter: &Painter,
        c: &Palette,
        pointer: Option<Pos2>,
        ctx: &egui::Context,
    ) {
        painter.rect(
            options_rect(),
            24.0,
            c.card,
            Stroke::new(1.0_f32, c.border),
        );
        theme::paint_tracked(
            painter,
            Pos2::new(36.0, OPTIONS_Y + 19.0),
            Align2::LEFT_CENTER,
            "TUNNEL OPTIONS",
            theme::medium(8.2),
            c.muted,
            1.4,
        );

        let locked = self.options_locked();
        if locked {
            theme::paint_tracked(
                painter,
                Pos2::new(354.0, OPTIONS_Y + 19.0),
                Align2::RIGHT_CENTER,
                "LOCKED",
                theme::medium(7.2),
                c.faint,
                1.3,
            );
        }

        let labels = [
            "Protocol",
            "Scan mode",
            "IP version",
            "Obfuscation",
            "Quick reconnect",
            "Appearance",
        ];

        for (index, label) in labels.iter().enumerate() {
            let row = row_rect(index);
            let enabled = index == 5 || !locked;
            let hovered = enabled && hover_at(pointer, row);
            let cy = row.center().y;

            if index < 5 {
                let open = matches!(self.open_menu, Some(kind) if kind.row() == index);
                let highlight = ctx.animate_bool_with_time(
                    Id::new(("row-hover", index)),
                    hovered || open,
                    0.10,
                );
                if highlight > 0.01 {
                    painter.rect(
                        row,
                        8.0,
                        theme::with_alpha(c.card_hi, (255.0 * highlight) as u8),
                        Stroke::NONE,
                    );
                }
            }

            let label_color = if index < 5 && locked {
                c.muted
            } else {
                c.text
            };
            painter.text(
                Pos2::new(38.0, cy),
                Align2::LEFT_CENTER,
                *label,
                theme::regular(10.6),
                label_color,
            );

            match index {
                0..=3 => {
                    let kind = match index {
                        0 => MenuKind::Protocol,
                        1 => MenuKind::Scan,
                        2 => MenuKind::Ip,
                        _ => MenuKind::Noize,
                    };
                    let value = menu_labels(kind)[self.current_index(kind)];
                    let open = self.open_menu == Some(kind);
                    let value_color = if locked {
                        c.faint
                    } else if open {
                        c.toggle_on
                    } else {
                        c.text
                    };
                    painter.text(
                        Pos2::new(340.0, cy),
                        Align2::RIGHT_CENTER,
                        value,
                        theme::regular(10.2),
                        value_color,
                    );
                    let chevron_color = if locked {
                        c.faint
                    } else if open {
                        c.toggle_on
                    } else {
                        c.muted
                    };
                    draw_chevron(painter, Pos2::new(348.5, cy), open, chevron_color);
                    if hovered {
                        ctx.set_cursor_icon(CursorIcon::PointingHand);
                    }
                }
                4 => {
                    draw_toggle(
                        painter,
                        c,
                        toggle_rect(index),
                        self.settings.quick_reconnect,
                        enabled,
                        hovered,
                        ctx,
                        Id::new(("toggle", index)),
                    );
                    if hovered {
                        ctx.set_cursor_icon(CursorIcon::PointingHand);
                    }
                }
                5 => {
                    let control = rect(190.0, cy - 11.0, 358.0, cy + 11.0);
                    painter.rect(control, 8.0, c.card_hi, Stroke::NONE);
                    for (seg_index, mode) in Appearance::ALL.iter().enumerate() {
                        let seg = appearance_seg_rect(seg_index);
                        let selected = self.settings.appearance == *mode;
                        let seg_hover = hover_at(pointer, seg);
                        if selected {
                            painter.rect(seg, 6.0, c.btn_bg, Stroke::NONE);
                        } else if seg_hover {
                            painter.rect(
                                seg,
                                6.0,
                                theme::with_alpha(c.border, 140),
                                Stroke::NONE,
                            );
                        }
                        let color = if selected {
                            c.btn_fg
                        } else if seg_hover {
                            c.text
                        } else {
                            c.muted
                        };
                        painter.text(
                            seg.center(),
                            Align2::CENTER_CENTER,
                            mode.label(),
                            theme::regular(8.6),
                            color,
                        );
                        if seg_hover {
                            ctx.set_cursor_icon(CursorIcon::PointingHand);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn draw_popup(
        &self,
        painter: &Painter,
        c: &Palette,
        kind: MenuKind,
        pointer: Option<Pos2>,
        ctx: &egui::Context,
    ) {
        let popup = popup_rect(kind);
        let shadow = Rect::from_min_size(popup.min + Vec2::new(0.0, 5.0), popup.size());
        painter.rect(
            shadow,
            12.0,
            Color32::from_black_alpha(if c.dark { 80 } else { 32 }),
            Stroke::NONE,
        );
        painter.rect(
            popup,
            12.0,
            c.popup,
            Stroke::new(1.0_f32, c.popup_border),
        );

        let current = self.current_index(kind);
        for (index, label) in menu_labels(kind).iter().enumerate() {
            let item = popup_item_rect(popup, index);
            let selected = index == current;
            let hovered = hover_at(pointer, item);
            if selected {
                painter.rect(
                    item,
                    8.0,
                    theme::with_alpha(c.toggle_on, 34),
                    Stroke::NONE,
                );
            } else if hovered {
                painter.rect(item, 8.0, c.card_hi, Stroke::NONE);
            }
            painter.text(
                Pos2::new(item.min.x + 12.0, item.center().y),
                Align2::LEFT_CENTER,
                *label,
                theme::regular(10.2),
                c.text,
            );
            let mark = Pos2::new(item.max.x - 12.0, item.center().y);
            if selected {
                painter.circle_filled(mark, 2.6, c.toggle_on);
            } else if hovered {
                painter.circle_stroke(mark, 2.3, Stroke::new(1.0_f32, c.faint));
            }
            if hovered {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
        }
    }

    fn draw_exit_confirm(
        &self,
        painter: &Painter,
        c: &Palette,
        pointer: Option<Pos2>,
        ctx: &egui::Context,
    ) {
        let t = ctx.animate_bool_with_time(Id::new("exit-confirm"), true, 0.16);
        let fade = |color: Color32| {
            theme::with_alpha(color, (color.a() as f32 * t).round() as u8)
        };

        painter.rect_filled(
            rect(0.0, 0.0, DESIGN_W, DESIGN_H),
            0.0,
            Color32::from_black_alpha((if c.dark { 150.0 } else { 70.0 } * t).round() as u8),
        );

        let panel = exit_confirm_rect();
        let shadow = Rect::from_min_size(panel.min + Vec2::new(0.0, 8.0), panel.size());
        painter.rect(
            shadow,
            22.0,
            Color32::from_black_alpha((if c.dark { 110.0 } else { 44.0 } * t).round() as u8),
            Stroke::NONE,
        );
        painter.rect(
            panel,
            22.0,
            fade(c.popup),
            Stroke::new(1.0_f32, fade(c.popup_border)),
        );

        // Power glyph inside a tinted circle.
        let badge = Pos2::new(195.0, 225.0);
        let danger = fade(c.danger);
        painter.circle(
            badge,
            18.0,
            fade(theme::with_alpha(c.danger, 38)),
            Stroke::new(1.2_f32, fade(theme::with_alpha(c.danger, 130))),
        );
        paint_ring_arc(
            painter,
            Pos2::new(badge.x, badge.y + 1.2),
            7.6,
            -55.0,
            290.0,
            2.2_f32,
            danger,
            0.0,
            1.0,
            0.0,
        );
        painter.line_segment(
            [
                Pos2::new(badge.x, badge.y - 9.8),
                Pos2::new(badge.x, badge.y - 0.8),
            ],
            Stroke::new(2.2_f32, danger),
        );

        painter.text(
            Pos2::new(195.0, 260.0),
            Align2::CENTER_CENTER,
            "Exit Aether VPN?",
            theme::medium(14.5),
            fade(c.text),
        );

        let body = if self.state == ConnState::Disconnected {
            "Are you sure you want to close Aether VPN?"
        } else {
            "Your VPN tunnel will disconnect before the app closes."
        };
        theme::paint_wrapped_centered(
            painter,
            195.0,
            291.0,
            body,
            theme::regular(10.2),
            fade(theme::mix(c.muted, c.text, 0.38)),
            252.0,
        );

        for (name, target, label, destructive) in [
            ("exit-cancel", exit_cancel_rect(), "Cancel", false),
            ("exit-accept", exit_accept_rect(), "Exit", true),
        ] {
            let hovered = hover_at(pointer, target);
            let h = ctx.animate_bool_with_time(Id::new(name), hovered, 0.10);
            let (fill, text_color, stroke) = if destructive {
                (
                    theme::mix(c.danger, Color32::BLACK, 0.12 * h),
                    c.btn_fg,
                    Stroke::NONE,
                )
            } else {
                (
                    theme::mix(c.popup, c.text, 0.08 + 0.08 * h),
                    c.text,
                    Stroke::new(1.0_f32, fade(c.popup_border)),
                )
            };
            painter.rect(target, 12.0, fade(fill), stroke);
            painter.text(
                target.center(),
                Align2::CENTER_CENTER,
                label,
                theme::medium(10.8),
                fade(text_color),
            );
            if hovered {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
        }
    }
}

fn paint_rate(
    painter: &Painter,
    center_x: f32,
    center_y: f32,
    bytes_per_sec: f64,
    color: Color32,
    unit_color: Color32,
) {
    let (number, unit) = core::rate_parts(bytes_per_sec);
    let dim = bytes_per_sec < 1.0;
    let number_color = if dim { theme::with_alpha(color, 120) } else { color };
    let unit_paint = if dim {
        theme::with_alpha(unit_color, 140)
    } else {
        unit_color
    };
    let number_font = theme::medium(25.5);
    let unit_font = theme::medium(10.0);
    let number_width = theme::text_width(painter, &number, number_font.clone());
    let unit_width = theme::tracked_width(painter, unit, unit_font.clone(), 0.6);
    let gap = 4.0;
    let total = number_width + gap + unit_width;
    let start_x = center_x - total * 0.5;
    painter.text(
        Pos2::new(start_x, center_y),
        Align2::LEFT_CENTER,
        &number,
        number_font,
        number_color,
    );
    theme::paint_tracked(
        painter,
        Pos2::new(start_x + number_width + gap, center_y + 5.0),
        Align2::LEFT_CENTER,
        unit,
        unit_font,
        unit_paint,
        0.6,
    );
}

fn draw_chevron(painter: &Painter, center: Pos2, open: bool, color: Color32) {
    let tip_y = center.y + if open { -2.2 } else { 2.2 };
    let side_y = center.y + if open { 2.0 } else { -2.0 };
    painter.line_segment(
        [
            Pos2::new(center.x - 4.0, side_y),
            Pos2::new(center.x, tip_y),
        ],
        Stroke::new(1.3_f32, color),
    );
    painter.line_segment(
        [
            Pos2::new(center.x, tip_y),
            Pos2::new(center.x + 4.0, side_y),
        ],
        Stroke::new(1.3_f32, color),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_toggle(
    painter: &Painter,
    c: &Palette,
    target: Rect,
    on: bool,
    enabled: bool,
    hovered: bool,
    ctx: &egui::Context,
    id: Id,
) {
    let t = ctx.animate_bool_with_time(id, on, 0.12);
    let track = if enabled {
        theme::mix(c.track, c.toggle_on, t)
    } else {
        theme::with_alpha(c.track, 130)
    };
    if hovered {
        painter.rect(
            target.expand2(Vec2::new(3.0, 3.0)),
            12.0,
            theme::with_alpha(c.toggle_on, 22),
            Stroke::NONE,
        );
    }
    painter.rect(target, 9.0, track, Stroke::NONE);
    let knob_x = target.min.x + 9.0 + (target.width() - 18.0) * t;
    let knob_color = if enabled {
        Color32::from_rgb(0xF7, 0xF6, 0xF2)
    } else {
        c.card_hi
    };
    painter.circle_filled(Pos2::new(knob_x, target.center().y), 6.5, knob_color);
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frames = self.frames.wrapping_add(1);
        if !self.corners_done && self.frames >= 3 {
            self.corners_done = crate::sys::enable_round_corners(APP_NAME);
        }

        let tray_events: Vec<TrayToApp> = self.tray_rx.try_iter().collect();
        for event in tray_events {
            self.handle_tray_event(ctx, event);
        }
        let core_events: Vec<CoreEvent> = self.events_rx.try_iter().collect();
        for event in core_events {
            self.handle_core_event(event, ctx);
        }
        // Alt+F4 or any OS close request goes through the confirm popup too.
        if !self.quitting && ctx.input(|input| input.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.request_exit(ctx);
        }
        if self.quitting {
            return;
        }
        // Detect an OS-minimized window. Rely on the Windows API first
        // (most reliable), then fall back to egui's viewport info.
        let minimized = crate::sys::is_window_minimized(APP_NAME)
            || ctx.input(|i| {
                let info = i.raw.viewports.get(&i.raw.viewport_id);
                let minimized = info
                    .and_then(|viewport| viewport.minimized)
                    .unwrap_or(false);
                let no_inner = info
                    .and_then(|viewport| viewport.inner_rect)
                    .map(|rect| rect.width() <= 0.0 || rect.height() <= 0.0)
                    .unwrap_or(false);
                minimized || no_inner
            });
        if minimized && !self.confirm_exit {
            // Move the OS-minimized window to the tray so the window stops
            // producing redraw work and the slow repaint interval takes effect.
            if !self.hidden {
                self.hide_to_tray(ctx);
            } else {
                self.gui_visible.store(false, Ordering::SeqCst);
            }
            self.ripples.clear();
            ctx.request_repaint_after(Duration::from_secs(3600));
            return;
        }
        if !self.hidden {
            self.gui_visible.store(true, Ordering::SeqCst);
        }
        if self.hidden {
            // Hidden in the tray: nothing to draw, so stop the redraw loop.
            // The tray still keeps the connection and wakes the app when its
            // state or an event needs it.
            self.ripples.clear();
            ctx.request_repaint_after(Duration::from_secs(3600));
            return;
        }

        if self.settings.appearance == Appearance::System
            && self.last_theme_check.elapsed() >= Duration::from_millis(1000)
        {
            self.last_theme_check = Instant::now();
            let dark = crate::sys::is_system_dark();
            if dark != self.system_dark {
                self.system_dark = dark;
                self.sync_theme(ctx);
            }
        }

        self.ripples
            .retain(|ripple| ripple.start.elapsed() < Duration::from_millis(760));

        let frame = egui::Frame::none()
            .fill(theme::palette(self.effective_dark).window)
            .inner_margin(egui::Margin::same(0.0));
        egui::CentralPanel::default()
            .frame(frame)
            .show(ctx, |ui| self.draw_page(ui, ctx));

        let pulsing = self
            .pulse_at
            .map(|at| at.elapsed() < Duration::from_millis(360))
            .unwrap_or(false);
        let growing = self.state_since.elapsed() < Duration::from_millis(700);
        if pulsing
            || growing
            || (!self.hidden && (self.ripples.iter().any(|r| r.start.elapsed() < Duration::from_millis(760)) || self.state == ConnState::Connecting || self.state == ConnState::Disconnecting))
            || matches!(
                self.state,
                ConnState::Connecting | ConnState::Disconnecting
            )
        {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else if self.state == ConnState::Connected {
            // An idle window only needs a repaint once a minute.
            ctx.request_repaint_after(Duration::from_secs(60));
        } else if self.settings.appearance == Appearance::System {
            ctx.request_repaint_after(Duration::from_millis(1500));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.cleanup_core();
    }
}
