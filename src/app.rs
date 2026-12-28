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
use crate::firefox::{self, CoreProcess, FxEvent, FxLocation, SignInView};
use crate::foxart;
use crate::settings::{
    Appearance, BypassRegion, FirefoxIp, FirefoxTransport, IpMode, Noize, Paths, Protocol,
    ScanMode, Settings, VpnMode,
};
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
/// Row that always holds the Appearance segmented control, in both modes.
const APPEARANCE_ROW: usize = 6;
const POPUP_ITEM_H: f32 = 28.0;
/// Long dropdowns (the Firefox server list) scroll inside a fixed popup.
const POPUP_MAX_VISIBLE: usize = 9;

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
    let cy = row_rect(APPEARANCE_ROW).center().y;
    let seg_w = 164.0 / 3.0;
    let x0 = 192.0 + index as f32 * seg_w;
    rect(x0, cy - 9.0, x0 + seg_w, cy + 9.0)
}

fn signin_back_rect() -> Rect {
    rect(20.0, 13.0, 48.0, 41.0)
}

fn signin_card_rect() -> Rect {
    rect(20.0, 56.0, 370.0, 548.0)
}

fn signin_input_rect(y: f32) -> Rect {
    rect(42.0, y, 348.0, y + 36.0)
}

/// Sign-in steps that wait for a typed code.
fn signin_input_step(step: &str) -> bool {
    matches!(
        step,
        "need_email_code" | "need_totp" | "need_unblock_code" | "need_captcha"
    )
}

fn signin_input_caption(step: &str) -> &'static str {
    match step {
        "need_totp" => "AUTHENTICATOR CODE",
        "need_unblock_code" => "UNBLOCK CODE",
        "need_captcha" => "CHARACTERS IN THE IMAGE",
        _ => "VERIFICATION CODE",
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SignInField {
    Email,
    Password,
    Code,
}

fn paint_signin_input(painter: &Painter, c: &Palette, box_rect: Rect) {
    painter.rect(
        box_rect,
        12.0,
        c.card_hi,
        Stroke::new(1.0_f32, c.border),
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_signin_button(
    painter: &Painter,
    c: &Palette,
    target: Rect,
    label: &str,
    primary: bool,
    hovered: bool,
    enabled: bool,
    ctx: &egui::Context,
    id: Id,
) {
    let t = ctx.animate_bool_with_time(id, hovered && enabled, 0.10);
    if primary {
        let fill = if enabled {
            theme::mix(c.btn_bg, c.btn_hover, t)
        } else {
            theme::mix(c.btn_bg, c.card, 0.55)
        };
        let text_color = if enabled {
            c.btn_fg
        } else {
            theme::mix(c.btn_fg, c.btn_bg, 0.45)
        };
        painter.rect(target, 12.0, fill, Stroke::NONE);
        painter.text(
            target.center(),
            Align2::CENTER_CENTER,
            label,
            theme::medium(10.8),
            text_color,
        );
    } else {
        let fill = if t > 0.01 {
            theme::with_alpha(c.card_hi, (255.0 * t) as u8)
        } else {
            Color32::TRANSPARENT
        };
        painter.rect(target, 12.0, fill, Stroke::new(1.0_f32, c.border));
        painter.text(
            target.center(),
            Align2::CENTER_CENTER,
            label,
            theme::medium(10.4),
            c.text,
        );
    }
    if hovered && enabled {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
}

fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buffer: u32 = 0;
    let mut bits = 0u32;
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return None,
        } as u32;
        buffer = (buffer << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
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
    Mode,
    Protocol,
    Scan,
    Ip,
    Noize,
    Location,
    Transport,
    FirefoxIp,
    Bypass,
}

impl MenuKind {
    fn row(self) -> usize {
        match self {
            MenuKind::Mode => 0,
            MenuKind::Protocol | MenuKind::Location => 1,
            MenuKind::Scan | MenuKind::Transport => 2,
            MenuKind::Ip | MenuKind::FirefoxIp => 3,
            MenuKind::Noize | MenuKind::Bypass => 4,
        }
    }
}

enum AccountRowTone {
    Muted,
    Text,
    Warn,
    Danger,
    Accent,
}

/// Where and how tall a dropdown opens below (or above) its row.
fn popup_rect_for_row(row: usize, visible_count: usize) -> Rect {
    let count = visible_count.min(POPUP_MAX_VISIBLE) as f32;
    let height = 8.0 + count * POPUP_ITEM_H;
    let row = row_rect(row);
    let below = row.max.y + 4.0;
    let y0 = if below + height > DESIGN_H - 8.0 {
        let above = row.min.y - 4.0 - height;
        if above >= 8.0 {
            above
        } else {
            (DESIGN_H - 8.0 - height).max(8.0)
        }
    } else {
        below
    };
    rect(174.0, y0, 358.0, y0 + height)
}

fn popup_item_rect(popup: Rect, index: usize) -> Rect {
    let y0 = popup.min.y + 4.0 + index as f32 * POPUP_ITEM_H;
    rect(popup.min.x + 4.0, y0, popup.max.x - 4.0, y0 + POPUP_ITEM_H)
}

/// Drawn scrollbar rail inside a scrollable dropdown.
fn popup_scroll_track(popup: Rect) -> Rect {
    rect(
        popup.max.x - 7.5,
        popup.min.y + 7.0,
        popup.max.x - 3.5,
        popup.max.y - 7.0,
    )
}

/// Thumb rect for the dropdown scrollbar at a given first-visible row.
fn popup_scroll_thumb(
    track: Rect,
    visible: usize,
    total: usize,
    scroll: usize,
    max_scroll: usize,
) -> Rect {
    let thumb_h = (track.height() * visible as f32 / total.max(1) as f32)
        .max(20.0)
        .min(track.height());
    let travel = (track.height() - thumb_h).max(0.0);
    let t = if max_scroll == 0 {
        0.0
    } else {
        (scroll as f32 / max_scroll as f32).clamp(0.0, 1.0)
    };
    let y0 = track.min.y + travel * t;
    rect(track.min.x, y0, track.max.x, y0 + thumb_h)
}

/// Wider invisible grab area around the scrollbar rail so the thumb is easy
/// to drag with a mouse without covering the item check mark.
fn popup_scroll_hit(popup: Rect) -> Rect {
    rect(
        popup.max.x - 14.0,
        popup.min.y + 4.0,
        popup.max.x,
        popup.max.y - 4.0,
    )
}

/// First visible row implied by a pointer at `y` while dragging a thumb whose
/// top was grabbed `grab_offset` points below its top edge.
fn popup_scroll_from_pointer(
    track: Rect,
    thumb_height: f32,
    grab_offset: f32,
    y: f32,
    max_scroll: usize,
) -> usize {
    let travel = (track.height() - thumb_height).max(0.0);
    if travel <= 0.0 || max_scroll == 0 {
        return 0;
    }
    let t = ((y - grab_offset - track.min.y) / travel).clamp(0.0, 1.0);
    ((t * max_scroll as f32).round() as usize).min(max_scroll)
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

/// Masks only the hidden middle of an email address: the first characters of
/// the local part and the whole domain stay readable, so people can still
/// tell which account is in use (`jane.doe@example.com` → `ja•••@example.com`).
fn mask_email(email: &str) -> String {
    let Some((local, domain)) = email.rsplit_once('@') else {
        return email.to_string();
    };
    let chars: Vec<char> = local.chars().collect();
    let keep = if chars.len() > 3 {
        2
    } else {
        chars.len().saturating_sub(1)
    };
    let hidden = chars.len() - keep;
    if hidden == 0 || domain.is_empty() {
        return email.to_string();
    }
    let mut out: String = chars[..keep].iter().collect();
    out.extend(std::iter::repeat('•').take(hidden.min(3)));
    out.push('@');
    out.push_str(domain);
    out
}

fn mask_emails(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for part in text.split_inclusive(char::is_whitespace) {
        let word = part.trim_end();
        let rest = &part[word.len()..];
        let trimmed =
            word.trim_end_matches(|ch: char| matches!(ch, '.' | ',' | ';' | ':' | ')' | '!' | '?'));
        let punct = &word[trimmed.len()..];
        if trimmed.contains('@') && !trimmed.starts_with('@') && !trimmed.ends_with('@') {
            out.push_str(&mask_email(trimmed));
        } else {
            out.push_str(trimmed);
        }
        out.push_str(punct);
        out.push_str(rest);
    }
    out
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
    popup_scroll: usize,
    popup_scroll_drag: Option<f32>,
    popup_scrollbar_active: bool,
    confirm_exit: bool,
    fx_core: Option<CoreProcess>,
    fx_stopping: Option<std::thread::JoinHandle<()>>,
    fx_ports: Option<(u16, u16)>,
    fx_ready: bool,
    fx_error: Option<String>,
    fx_accounts: Vec<firefox::AccountInfo>,
    fx_locations: Vec<FxLocation>,
    fx_locations_loading: bool,
    fx_locations_done: bool,
    fx_locations_next_try: Instant,
    fx_last_spawn: Option<Instant>,
    fx_last_account_poll: Option<Instant>,
    fx_events_tx: Sender<FxEvent>,
    fx_events_rx: Receiver<FxEvent>,
    signin_open: bool,
    signin_pending_open: bool,
    signin_busy: bool,
    signin_email: String,
    signin_password: String,
    signin_code: String,
    signin_view: Option<SignInView>,
    signin_error: Option<String>,
    signin_captcha: Option<(String, egui::TextureHandle, [usize; 2])>,
    signin_focus: Option<SignInField>,
    signin_seq: u64,
    signin_poll_id: Option<String>,
    tray: Option<TrayHandle>,
    tray_rx: Receiver<TrayToApp>,
    effective_dark: bool,
    applied_firefox: bool,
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
        let firefox = settings.mode == VpnMode::Firefox;

        let ctx = &cc.egui_ctx;
        ctx.options_mut(|options| options.zoom_with_keyboard = false);
        ctx.set_zoom_factor(zoom);
        theme::apply(ctx, effective_dark, firefox);

        let icon = image::load_from_memory(include_bytes!("../assets/icon.png"))
            .expect("embedded app icon")
            .to_rgba8();
        let logo_size = [icon.width() as usize, icon.height() as usize];
        let color_image = egui::ColorImage::from_rgba_unmultiplied(logo_size, icon.as_raw());
        let logo_options =
            egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
        let logo = ctx.load_texture("aether-logo", color_image, logo_options);

        let github_icon = image::load_from_memory(include_bytes!("../assets/github.png"))
            .expect("embedded github icon")
            .to_rgba8();
        let github_size = [github_icon.width() as usize, github_icon.height() as usize];
        let github_image =
            egui::ColorImage::from_rgba_unmultiplied(github_size, github_icon.as_raw());
        let github = ctx.load_texture("github-mark", github_image, egui::TextureOptions::LINEAR);

        let (events_tx, events_rx) = mpsc::channel();
        let (fx_events_tx, fx_events_rx) = mpsc::channel();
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
            popup_scroll: 0,
            popup_scroll_drag: None,
            popup_scrollbar_active: false,
            confirm_exit: false,
            fx_core: None,
            fx_stopping: None,
            fx_ports: None,
            fx_ready: false,
            fx_error: None,
            fx_accounts: Vec::new(),
            fx_locations: Vec::new(),
            fx_locations_loading: false,
            fx_locations_done: false,
            fx_locations_next_try: Instant::now(),
            fx_last_spawn: None,
            fx_last_account_poll: None,
            fx_events_tx,
            fx_events_rx,
            signin_open: false,
            signin_pending_open: false,
            signin_busy: false,
            signin_email: String::new(),
            signin_password: String::new(),
            signin_code: String::new(),
            signin_view: None,
            signin_error: None,
            signin_captcha: None,
            signin_focus: None,
            signin_seq: 0,
            signin_poll_id: None,
            tray,
            tray_rx,
            effective_dark,
            applied_firefox: firefox,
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
        let firefox = self.fx_enabled();
        if dark != self.effective_dark || firefox != self.applied_firefox {
            self.effective_dark = dark;
            self.applied_firefox = firefox;
            ctx.set_zoom_factor(self.zoom);
            theme::apply(ctx, dark, firefox);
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

    fn fx_enabled(&self) -> bool {
        self.settings.mode == VpnMode::Firefox
    }

    /// The Server dropdown's choices: Recommended, Fastest, then every
    /// country of the Firefox core's server list (once it has fetched it).
    fn location_options(&self) -> Vec<(String, String)> {
        let mut options = vec![
            (String::new(), "Recommended".to_string()),
            ("fastest".to_string(), "Fastest".to_string()),
        ];
        for location in &self.fx_locations {
            options.push((location.code.clone(), location.name.clone()));
        }
        options
    }

    fn row_menu_kind(&self, index: usize) -> Option<MenuKind> {
        if self.fx_enabled() {
            match index {
                0 => Some(MenuKind::Mode),
                1 => Some(MenuKind::Location),
                2 => Some(MenuKind::Transport),
                3 => Some(MenuKind::FirefoxIp),
                4 => Some(MenuKind::Bypass),
                _ => None,
            }
        } else {
            match index {
                0 => Some(MenuKind::Mode),
                1 => Some(MenuKind::Protocol),
                2 => Some(MenuKind::Scan),
                3 => Some(MenuKind::Ip),
                4 => Some(MenuKind::Noize),
                _ => None,
            }
        }
    }

    fn menu_labels(&self, kind: MenuKind) -> Vec<String> {
        match kind {
            MenuKind::Mode => VpnMode::ALL
                .iter()
                .map(|value| value.label().to_string())
                .collect(),
            MenuKind::Protocol => Protocol::ALL
                .iter()
                .map(|value| value.label().to_string())
                .collect(),
            MenuKind::Scan => ScanMode::ALL
                .iter()
                .map(|value| value.label().to_string())
                .collect(),
            MenuKind::Ip => IpMode::ALL
                .iter()
                .map(|value| value.label().to_string())
                .collect(),
            MenuKind::Noize => Noize::ALL
                .iter()
                .map(|value| value.label().to_string())
                .collect(),
            MenuKind::Location => self
                .location_options()
                .into_iter()
                .map(|(_, label)| label)
                .collect(),
            MenuKind::Transport => FirefoxTransport::ALL
                .iter()
                .map(|value| value.label().to_string())
                .collect(),
            MenuKind::FirefoxIp => FirefoxIp::ALL
                .iter()
                .map(|value| value.label().to_string())
                .collect(),
            MenuKind::Bypass => BypassRegion::ALL
                .iter()
                .map(|value| value.label().to_string())
                .collect(),
        }
    }

    fn popup_visible(&self, kind: MenuKind) -> usize {
        self.menu_labels(kind).len().min(POPUP_MAX_VISIBLE)
    }

    fn popup_rect(&self, kind: MenuKind) -> Rect {
        popup_rect_for_row(kind.row(), self.popup_visible(kind))
    }

    fn open_menu_at(&mut self, kind: MenuKind) {
        let label_count = self.menu_labels(kind).len();
        let visible = label_count.min(POPUP_MAX_VISIBLE);
        let max_scroll = label_count.saturating_sub(visible);
        let current = self.current_index(kind).min(label_count.saturating_sub(1));
        self.popup_scroll = current.saturating_sub(visible / 2).min(max_scroll);
        self.popup_scroll_drag = None;
        self.popup_scrollbar_active = false;
        self.open_menu = Some(kind);
    }

    /// Track, thumb, hit area and scroll range for a scrollable dropdown.
    fn popup_scroll_geometry(&self, kind: MenuKind) -> Option<(Rect, Rect, Rect, usize)> {
        let labels_len = self.menu_labels(kind).len();
        let visible = labels_len.min(POPUP_MAX_VISIBLE);
        let max_scroll = labels_len.saturating_sub(visible);
        if max_scroll == 0 {
            return None;
        }
        let popup = self.popup_rect(kind);
        let track = popup_scroll_track(popup);
        let scroll = self.popup_scroll.min(max_scroll);
        let thumb = popup_scroll_thumb(track, visible, labels_len, scroll, max_scroll);
        let hit = popup_scroll_hit(popup);
        Some((track, thumb, hit, max_scroll))
    }

    fn current_index(&self, kind: MenuKind) -> usize {
        match kind {
            MenuKind::Mode => VpnMode::ALL
                .iter()
                .position(|value| *value == self.settings.mode)
                .unwrap_or(0),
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
            MenuKind::Location => self
                .location_options()
                .iter()
                .position(|(code, _)| code == &self.settings.firefox_country)
                .unwrap_or(0),
            MenuKind::Transport => FirefoxTransport::ALL
                .iter()
                .position(|value| *value == self.settings.firefox_transport)
                .unwrap_or(0),
            MenuKind::FirefoxIp => FirefoxIp::ALL
                .iter()
                .position(|value| *value == self.settings.firefox_ip)
                .unwrap_or(0),
            MenuKind::Bypass => BypassRegion::ALL
                .iter()
                .position(|value| *value == self.settings.firefox_bypass)
                .unwrap_or(0),
        }
    }

    fn apply_menu_choice(&mut self, kind: MenuKind, index: usize) {
        let mut firefox_changed = false;
        match kind {
            MenuKind::Mode => {
                if let Some(value) = VpnMode::ALL.get(index) {
                    if self.settings.mode != *value {
                        self.settings.mode = *value;
                        self.error_text = None;
                        if *value == VpnMode::Aether {
                            self.stop_firefox_core_async();
                        }
                    }
                }
            }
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
            MenuKind::Location => {
                if let Some((code, _)) = self.location_options().get(index) {
                    self.settings.firefox_country = code.clone();
                    firefox_changed = true;
                }
            }
            MenuKind::Transport => {
                if let Some(value) = FirefoxTransport::ALL.get(index) {
                    self.settings.firefox_transport = *value;
                    firefox_changed = true;
                }
            }
            MenuKind::FirefoxIp => {
                if let Some(value) = FirefoxIp::ALL.get(index) {
                    self.settings.firefox_ip = *value;
                    firefox_changed = true;
                }
            }
            MenuKind::Bypass => {
                if let Some(value) = BypassRegion::ALL.get(index) {
                    self.settings.firefox_bypass = *value;
                    firefox_changed = true;
                }
            }
        }
        self.persist_settings();
        if firefox_changed {
            self.push_firefox_settings();
        }
    }

    fn firefox_location_label(&self) -> String {
        let country = self.settings.firefox_country.trim();
        if country.is_empty() {
            "AUTO".into()
        } else if country.eq_ignore_ascii_case("fastest") {
            "FASTEST".into()
        } else {
            country.to_ascii_uppercase()
        }
    }

    fn firefox_account_row(&self) -> (String, AccountRowTone) {
        if !self.fx_ready {
            if self.fx_error.is_some() {
                return ("Unavailable".into(), AccountRowTone::Danger);
            }
            return ("Starting…".into(), AccountRowTone::Muted);
        }
        if self.fx_accounts.is_empty() {
            return ("Sign in".into(), AccountRowTone::Accent);
        }
        let active = self
            .fx_accounts
            .iter()
            .find(|account| account.enabled && account.active)
            .or_else(|| self.fx_accounts.iter().find(|account| account.enabled))
            .or_else(|| self.fx_accounts.first());
        match active {
            Some(account) if account.needs_sign_in() => {
                ("Sign in again".into(), AccountRowTone::Warn)
            }
            Some(account) if !account.enabled => ("Disabled".into(), AccountRowTone::Muted),
            Some(account) => (
                shorten(&mask_email(&account.email), 26),
                AccountRowTone::Text,
            ),
            None => ("Sign in".into(), AccountRowTone::Accent),
        }
    }

    fn push_firefox_settings(&mut self) {
        if !self.fx_enabled() || !self.fx_ready {
            return;
        }
        let Some((api_port, _)) = self.fx_ports else {
            return;
        };
        let dir = self.paths.firefox_dir();
        let Some(token) = firefox::read_token(&dir) else {
            return;
        };
        let _ = firefox::push_settings(api_port, &token, &self.settings);
    }

    fn refresh_firefox_accounts(&mut self) {
        let Some((api_port, _)) = self.fx_ports else {
            return;
        };
        let dir = self.paths.firefox_dir();
        let Some(token) = firefox::read_token(&dir) else {
            return;
        };
        if let Ok(accounts) = firefox::fetch_accounts(api_port, &token) {
            if accounts != self.fx_accounts {
                self.fx_accounts = accounts;
            }
        }
    }

    fn start_firefox_locations_fetch(&mut self, ctx: &egui::Context) {
        let Some((api_port, _)) = self.fx_ports else {
            return;
        };
        let dir = self.paths.firefox_dir();
        let Some(token) = firefox::read_token(&dir) else {
            return;
        };
        self.fx_locations_loading = true;
        let tx = self.fx_events_tx.clone();
        let wake = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("fx-locations".into())
            .spawn(move || {
                let result = firefox::fetch_locations(api_port, &token);
                let _ = tx.send(FxEvent::Locations(result));
                wake.request_repaint();
            });
        if spawned.is_err() {
            self.fx_locations_loading = false;
            self.fx_locations_next_try = Instant::now() + Duration::from_secs(30);
        }
    }

    fn handle_fx_event(&mut self, event: FxEvent, ctx: &egui::Context) {
        match event {
            FxEvent::Locations(Ok(locations)) => {
                self.fx_locations = locations;
                self.fx_locations_loading = false;
                self.fx_locations_done = true;
            }
            FxEvent::Locations(Err(_)) => {
                self.fx_locations_loading = false;
                self.fx_locations_next_try = Instant::now() + Duration::from_secs(30);
            }
            FxEvent::SignIn { seq, result } => {
                if seq != self.signin_seq || !self.signin_open {
                    return;
                }
                match result {
                    Ok(view) => {
                        self.signin_busy = false;
                        self.signin_error = None;
                        self.apply_signin_view(ctx, view);
                    }
                    Err(err) => {
                        self.signin_busy = false;
                        self.signin_error = Some(err);
                        ctx.request_repaint();
                    }
                }
            }
        }
    }

    /// Keeps the embedded Firefox core running while Firefox mode is selected:
    /// starts it when needed, waits for its API, pushes our settings and polls
    /// the account list (for the account row) and the server list.
    fn ensure_firefox_core(&mut self, ctx: &egui::Context) {
        if !self.fx_enabled() {
            if self.fx_core.is_some() {
                self.stop_firefox_core_async();
            }
            return;
        }
        // A quick switch back waits here (without blocking) for the previous
        // core to finish exiting before starting a fresh one on the same ports.
        if self
            .fx_stopping
            .as_ref()
            .map(|worker| worker.is_finished())
            .unwrap_or(false)
        {
            if let Some(worker) = self.fx_stopping.take() {
                let _ = worker.join();
            }
        }
        if self.fx_stopping.is_some() {
            ctx.request_repaint_after(Duration::from_millis(30));
            return;
        }
        let fx_dir = self.paths.firefox_dir();

        if let Some(core) = self.fx_core.as_mut() {
            if !core.is_running() {
                let detail = core.stderr_detail();
                self.fx_core = None;
                self.fx_ready = false;
                self.fx_ports = None;
                self.fx_last_spawn = Some(Instant::now());
                let detail = detail.trim();
                self.fx_error = Some(if detail.is_empty() {
                    "The Firefox engine stopped.".into()
                } else {
                    shorten(&format!("The Firefox engine stopped: {detail}"), 120)
                });
            }
        }

        if self.fx_core.is_none() {
            if !self.paths.firefox_exe().is_file() {
                self.fx_error = Some("Firefox core is missing from the assets folder.".into());
                return;
            }
            // Never replace a core the running session is using; wait for the
            // worker to report the stop first.
            if self.state != ConnState::Disconnected {
                ctx.request_repaint_after(Duration::from_millis(300));
                return;
            }
            let can_spawn = self
                .fx_last_spawn
                .map(|at| at.elapsed() >= Duration::from_millis(1200))
                .unwrap_or(true);
            if !can_spawn {
                ctx.request_repaint_after(Duration::from_millis(200));
                return;
            }
            self.fx_last_spawn = Some(Instant::now());
            match firefox::prepare_data_dir(&self.paths) {
                Ok((api_port, socks_port)) => {
                    match CoreProcess::spawn(&self.paths.firefox_exe(), &fx_dir) {
                        Ok(process) => {
                            self.fx_core = Some(process);
                            self.fx_ports = Some((api_port, socks_port));
                            self.fx_ready = false;
                            self.fx_error = None;
                        }
                        Err(err) => self.fx_error = Some(err),
                    }
                }
                Err(err) => self.fx_error = Some(err),
            }
        }

        let Some((api_port, _)) = self.fx_ports else {
            ctx.request_repaint_after(Duration::from_millis(300));
            return;
        };

        if !self.fx_ready {
            if let Some(token) = firefox::read_token(&fx_dir) {
                if firefox::api_status(api_port, &token).is_ok() {
                    self.fx_ready = true;
                    self.fx_error = None;
                    self.fx_last_account_poll = None;
                    if self.state == ConnState::Disconnected {
                        self.push_firefox_settings();
                    }
                    if self.signin_pending_open {
                        self.signin_pending_open = false;
                        self.begin_signin_page();
                    }
                }
            }
            if !self.fx_ready {
                ctx.request_repaint_after(Duration::from_millis(120));
                return;
            }
        }

        if self.state == ConnState::Disconnected {
            let due = self
                .fx_last_account_poll
                .map(|at| at.elapsed() >= Duration::from_millis(2000))
                .unwrap_or(true);
            if due {
                self.fx_last_account_poll = Some(Instant::now());
                self.refresh_firefox_accounts();
            }
            if !self.fx_locations_done
                && !self.fx_locations_loading
                && Instant::now() >= self.fx_locations_next_try
            {
                self.start_firefox_locations_fetch(ctx);
            }
            ctx.request_repaint_after(Duration::from_millis(700));
        }
    }

    fn firefox_api(&self) -> Option<(u16, String)> {
        let (api_port, _) = self.fx_ports?;
        let token = firefox::read_token(&self.paths.firefox_dir())?;
        Some((api_port, token))
    }

    /// Opens the app's own sign-in page for the Firefox account row.
    fn open_signin(&mut self, ctx: &egui::Context) {
        self.ensure_firefox_core(ctx);
        if !self.fx_ready {
            if self.fx_error.is_none() {
                self.signin_pending_open = true;
            }
            ctx.request_repaint();
            return;
        }
        self.begin_signin_page();
    }

    fn begin_signin_page(&mut self) {
        self.open_menu = None;
        self.signin_open = true;
        self.signin_busy = false;
        self.signin_email.clear();
        self.signin_password.clear();
        self.signin_code.clear();
        self.signin_view = None;
        self.signin_error = None;
        self.signin_captcha = None;
        self.signin_focus = Some(SignInField::Email);
        self.signin_poll_id = None;
        self.signin_seq = self.signin_seq.wrapping_add(1);
    }

    fn reset_signin(&mut self) {
        self.signin_open = false;
        self.signin_pending_open = false;
        self.signin_busy = false;
        self.signin_email.clear();
        self.signin_password.clear();
        self.signin_code.clear();
        self.signin_view = None;
        self.signin_error = None;
        self.signin_captcha = None;
        self.signin_focus = None;
        self.signin_poll_id = None;
        self.signin_seq = self.signin_seq.wrapping_add(1);
    }

    fn cancel_signin(&mut self, ctx: &egui::Context) {
        if let Some(view) = self.signin_view.take() {
            if !view.finished() && !view.id.is_empty() {
                if let Some((api_port, token)) = self.firefox_api() {
                    let id = view.id.clone();
                    let _ = std::thread::Builder::new()
                        .name("fx-signin-cancel".into())
                        .spawn(move || {
                            let _ = firefox::signin_cancel(api_port, &token, &id);
                        });
                }
            }
        }
        self.reset_signin();
        ctx.request_repaint();
    }

    fn retry_signin(&mut self, ctx: &egui::Context) {
        self.signin_view = None;
        self.signin_error = None;
        self.signin_code.clear();
        self.signin_captcha = None;
        self.signin_busy = false;
        self.signin_password.clear();
        self.signin_focus = if self.signin_email.trim().is_empty() {
            Some(SignInField::Email)
        } else {
            Some(SignInField::Password)
        };
        self.signin_poll_id = None;
        self.signin_seq = self.signin_seq.wrapping_add(1);
        ctx.request_repaint();
    }

    /// Sends the email and password, or the answer to the current step.
    fn submit_signin(&mut self, ctx: &egui::Context) {
        if self.signin_busy || !self.signin_open {
            return;
        }
        let Some((api_port, token)) = self.firefox_api() else {
            self.signin_error = Some("The Firefox engine is not ready yet.".into());
            return;
        };
        let current = self.signin_view.clone();
        let step = current
            .as_ref()
            .map(|view| view.step.clone())
            .unwrap_or_default();
        self.signin_error = None;
        if current.as_ref().map_or(true, |view| view.finished()) {
            let email = self.signin_email.trim().to_string();
            let password = self.signin_password.clone();
            if email.is_empty() || password.is_empty() {
                self.signin_error =
                    Some("Enter your Firefox account email and password.".into());
                return;
            }
            self.signin_seq = self.signin_seq.wrapping_add(1);
            let seq = self.signin_seq;
            self.signin_busy = true;
            self.signin_poll_id = None;
            self.signin_password.clear();
            self.signin_view = None;
            self.signin_captcha = None;
            self.signin_focus = None;
            let tx = self.fx_events_tx.clone();
            let wake = ctx.clone();
            let spawned = std::thread::Builder::new()
                .name("fx-signin".into())
                .spawn(move || {
                    let result = firefox::signin_start(api_port, &token, &email, &password);
                    let _ = tx.send(FxEvent::SignIn { seq, result });
                    wake.request_repaint();
                });
            if spawned.is_err() {
                self.signin_busy = false;
                self.signin_error = Some("Could not start the sign-in.".into());
            }
        } else if step.starts_with("need_") {
            let Some(view) = current else {
                return;
            };
            let value = if step == "need_email_link" {
                "continue".to_string()
            } else {
                self.signin_code.trim().to_string()
            };
            if value.is_empty() {
                self.signin_error = Some("Enter the code.".into());
                return;
            }
            let seq = self.signin_seq;
            self.signin_busy = true;
            self.signin_code.clear();
            self.signin_focus = None;
            let tx = self.fx_events_tx.clone();
            let wake = ctx.clone();
            let spawned = std::thread::Builder::new()
                .name("fx-signin".into())
                .spawn(move || {
                    // A taken answer comes back before the core moves off
                    // the step it answered. The poller reports the next
                    // step, so only a failed answer is sent from here.
                    if let Err(err) = firefox::signin_answer(api_port, &token, &view.id, &value) {
                        let _ = tx.send(FxEvent::SignIn {
                            seq,
                            result: Err(err),
                        });
                        wake.request_repaint();
                    }
                });
            if spawned.is_err() {
                self.signin_busy = false;
                self.signin_error = Some("Could not answer the sign-in.".into());
            }
        }
    }

    fn apply_signin_view(&mut self, ctx: &egui::Context, view: SignInView) {
        let previous_step = self.signin_view.as_ref().map(|old| old.step.clone());
        let previous_captcha = self
            .signin_view
            .as_ref()
            .map(|old| old.captcha.clone())
            .unwrap_or_default();
        if view.step == "need_captcha" && view.captcha.starts_with("data:image/") {
            self.set_signin_captcha(ctx, &view.captcha);
        } else {
            self.signin_captcha = None;
        }
        if view.needs_input()
            && (previous_step.as_deref() != Some(view.step.as_str())
                || previous_captcha != view.captcha)
        {
            self.signin_code.clear();
            self.signin_password.clear();
            self.signin_focus = Some(SignInField::Code);
        }
        if view.step == "done" {
            self.refresh_firefox_accounts();
        }
        if !view.finished()
            && !view.id.is_empty()
            && self.signin_poll_id.as_deref() != Some(view.id.as_str())
        {
            self.signin_poll_id = Some(view.id.clone());
            self.spawn_signin_poll(ctx, view.id.clone(), self.signin_seq);
        }
        self.signin_view = Some(view);
        ctx.request_repaint();
    }

    /// Polls the sign-in state until it ends, and sends every change to the
    /// page. The core takes an answer and moves on a moment later, so its
    /// answer call can still return the old step; the page follows the
    /// session by polling, like the core's own web page does.
    fn spawn_signin_poll(&mut self, ctx: &egui::Context, id: String, seq: u64) {
        let Some((api_port, token)) = self.firefox_api() else {
            return;
        };
        let tx = self.fx_events_tx.clone();
        let wake = ctx.clone();
        let _ = std::thread::Builder::new()
            .name("fx-signin-poll".into())
            .spawn(move || {
                let mut failures = 0u32;
                let mut last: Option<SignInView> = None;
                loop {
                    std::thread::sleep(Duration::from_millis(700));
                    match firefox::signin_status(api_port, &token, &id) {
                        Ok(view) => {
                            failures = 0;
                            let finished = view.finished();
                            if last.as_ref() != Some(&view) {
                                let _ = tx.send(FxEvent::SignIn {
                                    seq,
                                    result: Ok(view.clone()),
                                });
                                wake.request_repaint();
                                last = Some(view);
                            }
                            if finished {
                                break;
                            }
                        }
                        Err(_) => {
                            failures += 1;
                            if failures >= 5 {
                                break;
                            }
                        }
                    }
                }
            });
    }

    fn set_signin_captcha(&mut self, ctx: &egui::Context, data_url: &str) {
        if let Some((existing, _, _)) = &self.signin_captcha {
            if existing == data_url {
                return;
            }
        }
        let Some((header, payload)) = data_url.split_once(',') else {
            self.signin_captcha = None;
            return;
        };
        if !header.contains(";base64") {
            self.signin_captcha = None;
            return;
        }
        let Some(bytes) = decode_base64(payload) else {
            self.signin_captcha = None;
            return;
        };
        let Ok(image) = image::load_from_memory(&bytes) else {
            self.signin_captcha = None;
            return;
        };
        let rgba = image.to_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        let color_image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
        let texture =
            ctx.load_texture("signin-captcha", color_image, egui::TextureOptions::LINEAR);
        self.signin_captcha = Some((data_url.to_string(), texture, size));
    }

    /// The reason a sign-in step or a failed sign-in shows, in plain words.
    fn signin_problem(&self, view: &SignInView) -> String {
        match view.error_code.as_str() {
            "blocked" => {
                "Mozilla's security check blocked this sign-in. Try again later.".into()
            }
            "dns" => "DNS did not answer. Check your internet connection and try again.".into(),
            "token_blocked" => "Mozilla did not finish adding the account. Try again.".into(),
            _ => {
                if !view.error.trim().is_empty() {
                    mask_emails(view.error.trim())
                } else if view.finished() {
                    mask_emails(view.message.trim())
                } else {
                    String::new()
                }
            }
        }
    }

    fn signin_captcha_height(&self) -> f32 {
        match &self.signin_captcha {
            Some((_, _, size)) => {
                (240.0 * size[1] as f32 / size[0].max(1) as f32).min(130.0)
            }
            None => 0.0,
        }
    }

    /// Y where the content of a waiting step ends, so the buttons keep the
    /// same place while drawing and when a click is checked.
    fn signin_step_end(&self) -> f32 {
        let Some(view) = self.signin_view.as_ref() else {
            return 190.0;
        };
        let mut end = 190.0;
        if view.step == "need_captcha" && self.signin_captcha.is_some() {
            end = 172.0 + self.signin_captcha_height() + 16.0;
        }
        if signin_input_step(&view.step) {
            end += 54.0;
        }
        if !self.signin_problem(view).is_empty() {
            end += 44.0;
        }
        end
    }

    fn signin_primary_rect(&self) -> Rect {
        match self.signin_view.as_ref().map(|view| view.step.as_str()) {
            None | Some("failed") | Some("cancelled") | Some("done") => {
                rect(42.0, 330.0, 348.0, 366.0)
            }
            Some(_) => {
                let y = self.signin_step_end() + 14.0;
                rect(42.0, y, 348.0, y + 36.0)
            }
        }
    }

    fn signin_secondary_rect(&self) -> Rect {
        match self.signin_view.as_ref().map(|view| view.step.as_str()) {
            Some("done") => Rect::NOTHING,
            None | Some("failed") | Some("cancelled") => rect(42.0, 376.0, 348.0, 408.0),
            Some(_) => {
                let y = self.signin_primary_rect().max.y + 10.0;
                rect(42.0, y, 348.0, y + 32.0)
            }
        }
    }

    fn reset_firefox_state(&mut self) {
        self.fx_ready = false;
        self.fx_ports = None;
        self.fx_error = None;
        self.fx_accounts.clear();
        self.fx_last_spawn = None;
        self.fx_last_account_poll = None;
        self.fx_locations_loading = false;
        self.reset_signin();
    }

    /// Stops the embedded core off the UI thread so switching to Aether is
    /// instant; the worker reaps the old process in the background.
    fn stop_firefox_core_async(&mut self) {
        if let Some(core) = self.fx_core.take() {
            if let Some(worker) = core.stop_in_background() {
                self.fx_stopping = Some(worker);
            }
        }
        self.reset_firefox_state();
    }

    fn shutdown_firefox_core(&mut self) {
        if let Some(mut core) = self.fx_core.take() {
            core.stop();
        }
        if let Some(worker) = self.fx_stopping.take() {
            let _ = worker.join();
        }
        self.reset_firefox_state();
    }

    fn start_connect(&mut self, ctx: &egui::Context) {
        if let Some(error) = self.startup_error.clone() {
            self.error_text = Some(error);
            return;
        }
        if self.fx_enabled() {
            if !self.paths.firefox_exe().is_file() {
                self.error_text = Some("Firefox core is missing from the assets folder.".into());
                return;
            }
        self.ensure_firefox_core(ctx);
            if self.fx_ports.is_none() {
                self.error_text = Some(
                    self.fx_error
                        .clone()
                        .unwrap_or_else(|| "Firefox engine could not start.".into()),
                );
                return;
            }
        } else if !self.paths.exe_path().is_file() {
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
        self.stage = if self.fx_enabled() {
            "Starting Firefox VPN…".into()
        } else {
            "Starting Aether…".into()
        };
        self.set_state(ConnState::Connecting);
        self.rates = (0.0, 0.0);
        self.connected_at = None;
        self.sync_tray(TrayState::Connecting);

        let (_, firefox_socks_port) = self
            .fx_ports
            .unwrap_or((firefox::DEFAULT_API_PORT, firefox::DEFAULT_SOCKS_PORT));
        let config = ConnectConfig {
            exe: self.paths.exe_path(),
            config: self.paths.config_path(),
            log_path: self.paths.log_path(),
            data_dir: self.paths.data_dir.clone(),
            assets_dir: self.paths.assets_dir.clone(),
            settings: self.settings.clone(),
            firefox_socks_port,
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
        self.shutdown_firefox_core();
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
            (Some(kind), Some(pos)) => self.popup_rect(kind).contains(pos),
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

        if self.signin_open {
            if signin_back_rect().contains(pos) {
                self.cancel_signin(ctx);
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
            let step = self.signin_view.as_ref().map(|view| view.step.clone());
            match step.as_deref() {
                Some("done") => {
                    if self.signin_primary_rect().contains(pos) {
                        self.reset_signin();
                    }
                }
                Some("failed") | Some("cancelled") => {
                    if self.signin_primary_rect().contains(pos) {
                        self.retry_signin(ctx);
                    } else if self.signin_secondary_rect().contains(pos) {
                        self.cancel_signin(ctx);
                    }
                }
                Some("working") => {
                    if self.signin_secondary_rect().contains(pos) {
                        self.cancel_signin(ctx);
                    }
                }
                _ => {
                    if self.signin_primary_rect().contains(pos) {
                        self.submit_signin(ctx);
                    } else if self.signin_secondary_rect().contains(pos) {
                        self.cancel_signin(ctx);
                    }
                }
            }
            return;
        }

        if let Some(kind) = self.open_menu {
            if self.popup_scrollbar_active {
                // The press started on the scrollbar: a click there scrolls
                // (or finishes a drag) and must not pick an item or close.
                self.popup_scrollbar_active = false;
                self.popup_scroll_drag = None;
                return;
            }
            let popup = self.popup_rect(kind);
            let label_count = self.menu_labels(kind).len();
            let visible = label_count.min(POPUP_MAX_VISIBLE);
            let max_scroll = label_count.saturating_sub(visible);
            let scroll = self.popup_scroll.min(max_scroll);
            let mut chosen = None;
            for display in 0..visible {
                if popup_item_rect(popup, display).contains(pos) {
                    chosen = Some(scroll + display);
                    break;
                }
            }
            if let Some(index) = chosen {
                self.apply_menu_choice(kind, index);
                self.sync_theme(ctx);
            }
            self.open_menu = None;
            self.popup_scroll_drag = None;
            self.popup_scrollbar_active = false;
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

        for row in 0..APPEARANCE_ROW {
            if row_rect(row).contains(pos) {
                if let Some(kind) = self.row_menu_kind(row) {
                    self.open_menu_at(kind);
                } else if self.fx_enabled() {
                    self.open_signin(ctx);
                } else {
                    self.settings.quick_reconnect = !self.settings.quick_reconnect;
                    self.persist_settings();
                }
                return;
            }
        }
    }

    fn draw_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.allocate_exact_size(Vec2::new(DESIGN_W, DESIGN_H), Sense::hover());
        let pointer = ctx.pointer_interact_pos();
        let primary_down = ctx.input(|input| input.pointer.primary_down());
        let primary_pressed = ctx.input(|input| input.pointer.primary_pressed());
        let primary_clicked = ctx.input(|input| input.pointer.primary_clicked());
        if self.open_menu.is_none() || (!primary_down && !primary_clicked) {
            self.popup_scroll_drag = None;
            self.popup_scrollbar_active = false;
        }
        if primary_clicked {
            if let Some(pos) = pointer {
                self.handle_pointer_click(ctx, pos);
            }
        }
        // Scrollbar clicks and dragging for long dropdowns (the server list).
        if let Some(kind) = self.open_menu {
            if let Some((track, thumb, hit, max_scroll)) = self.popup_scroll_geometry(kind) {
                if let Some(pos) = pointer {
                    if primary_pressed && hit.contains(pos) {
                        let offset = if thumb.contains(pos) {
                            pos.y - thumb.min.y
                        } else {
                            thumb.height() * 0.5
                        };
                        self.popup_scroll_drag = Some(offset);
                        self.popup_scrollbar_active = true;
                    }
                }
                if let Some(offset) = self.popup_scroll_drag {
                    if primary_down {
                        if let Some(pos) = pointer {
                            let scroll = popup_scroll_from_pointer(
                                track,
                                thumb.height(),
                                offset,
                                pos.y,
                                max_scroll,
                            );
                            if scroll != self.popup_scroll {
                                self.popup_scroll = scroll;
                                ctx.request_repaint();
                            }
                        }
                    } else {
                        self.popup_scroll_drag = None;
                    }
                }
            } else {
                self.popup_scroll_drag = None;
            }
        }
        if self.confirm_exit && ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.confirm_exit = false;
        }
        if !self.confirm_exit && self.signin_open {
            if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
                self.cancel_signin(ctx);
            } else if ctx.input(|input| input.key_pressed(egui::Key::Enter))
                && self
                    .signin_view
                    .as_ref()
                    .map_or(true, |view| view.needs_input())
            {
                self.submit_signin(ctx);
            }
        }
        if self.quitting {
            return;
        }

        // Wheel scrolling for dropdowns longer than their popup (the server list).
        if let Some(kind) = self.open_menu {
            let label_count = self.menu_labels(kind).len();
            let visible = label_count.min(POPUP_MAX_VISIBLE);
            let max_scroll = label_count.saturating_sub(visible);
            self.popup_scroll = self.popup_scroll.min(max_scroll);
            if max_scroll > 0 {
                let scroll_delta = ctx.input(|input| {
                    let smooth = input.smooth_scroll_delta.y;
                    if smooth.abs() > 0.5 {
                        smooth
                    } else {
                        input.raw_scroll_delta.y
                    }
                });
                let over_popup = pointer
                    .map(|pos| self.popup_rect(kind).contains(pos))
                    .unwrap_or(false);
                if over_popup && scroll_delta.abs() > 0.5 {
                    let steps = ((scroll_delta.abs() / (POPUP_ITEM_H * 0.6)).ceil() as usize).max(1);
                    if scroll_delta < 0.0 {
                        self.popup_scroll = (self.popup_scroll + steps).min(max_scroll);
                    } else {
                        self.popup_scroll = self.popup_scroll.saturating_sub(steps);
                    }
                    ctx.request_repaint();
                }
            }
        }

        let painter = ui.painter().clone();
        let c = theme::palette_for(self.effective_dark, self.fx_enabled());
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

        if self.signin_open {
            let signin_pointer = if self.confirm_exit { None } else { pointer };
            self.draw_signin_page(ui, &painter, &c, signin_pointer, ctx);
            if self.confirm_exit {
                self.draw_exit_confirm(&painter, &c, pointer, ctx);
            }
            return;
        }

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

    fn draw_signin_page(
        &mut self,
        ui: &mut egui::Ui,
        painter: &Painter,
        c: &Palette,
        pointer: Option<Pos2>,
        ctx: &egui::Context,
    ) {
        // Top bar: back arrow, title and the window buttons.
        let back = signin_back_rect();
        let back_hover = hover_at(pointer, back);
        let back_t = ctx.animate_bool_with_time(Id::new("signin-back"), back_hover, 0.10);
        if back_t > 0.01 {
            painter.rect(
                back,
                9.0,
                theme::with_alpha(c.card_hi, (235.0 * back_t) as u8),
                Stroke::NONE,
            );
        }
        let bc = if back_hover { c.text } else { c.muted };
        let bc_center = back.center();
        painter.line_segment(
            [
                Pos2::new(bc_center.x + 2.0, bc_center.y - 4.5),
                Pos2::new(bc_center.x - 2.5, bc_center.y),
            ],
            Stroke::new(1.5_f32, bc),
        );
        painter.line_segment(
            [
                Pos2::new(bc_center.x - 2.5, bc_center.y),
                Pos2::new(bc_center.x + 2.0, bc_center.y + 4.5),
            ],
            Stroke::new(1.5_f32, bc),
        );
        if back_hover {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        painter.text(
            Pos2::new(60.0, 27.0),
            Align2::LEFT_CENTER,
            "Sign in",
            theme::medium(13.0),
            c.text,
        );

        for (name, target, is_close) in [
            ("signin-min", btn_min_rect(), false),
            ("signin-close", btn_close_rect(), true),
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

        painter.rect(
            signin_card_rect(),
            24.0,
            c.card,
            Stroke::new(1.0_f32, c.border),
        );

        let step = self.signin_view.as_ref().map(|view| view.step.clone());
        match step.as_deref() {
            None => self.draw_signin_start(ui, painter, c, pointer, ctx),
            Some("done") => self.draw_signin_done(painter, c, pointer, ctx),
            Some("failed") | Some("cancelled") => {
                self.draw_signin_failed(painter, c, pointer, ctx)
            }
            Some("working") => self.draw_signin_working(painter, c, pointer, ctx),
            Some(_) => self.draw_signin_step(ui, painter, c, pointer, ctx),
        }
    }

    fn draw_signin_start(
        &mut self,
        ui: &mut egui::Ui,
        painter: &Painter,
        c: &Palette,
        pointer: Option<Pos2>,
        ctx: &egui::Context,
    ) {
        painter.text(
            Pos2::new(42.0, 96.0),
            Align2::LEFT_CENTER,
            "Firefox account",
            theme::medium(15.0),
            c.text,
        );
        let sub = painter.layout(
            "Sign in with your Firefox account email and password.".to_string(),
            theme::regular(9.6),
            c.muted,
            292.0,
        );
        painter.galley(Pos2::new(42.0, 114.0), sub, c.muted);

        theme::paint_tracked(
            painter,
            Pos2::new(42.0, 166.0),
            Align2::LEFT_CENTER,
            "EMAIL",
            theme::medium(7.6),
            c.muted,
            1.3,
        );
        let email_box = signin_input_rect(178.0);
        paint_signin_input(painter, c, email_box);
        theme::paint_tracked(
            painter,
            Pos2::new(42.0, 232.0),
            Align2::LEFT_CENTER,
            "PASSWORD",
            theme::medium(7.6),
            c.muted,
            1.3,
        );
        let pass_box = signin_input_rect(244.0);
        paint_signin_input(painter, c, pass_box);

        if let Some(error) = &self.signin_error {
            theme::paint_wrapped_centered(
                painter,
                195.0,
                306.0,
                &shorten(error, 150),
                theme::regular(9.4),
                c.danger,
                292.0,
            );
        }

        let busy = self.signin_busy;
        let primary = self.signin_primary_rect();
        paint_signin_button(
            painter,
            c,
            primary,
            if busy { "Signing in…" } else { "Sign in" },
            true,
            hover_at(pointer, primary) && !busy,
            !busy,
            ctx,
            Id::new("signin-primary"),
        );
        let secondary = self.signin_secondary_rect();
        paint_signin_button(
            painter,
            c,
            secondary,
            "Cancel",
            false,
            hover_at(pointer, secondary) && !busy,
            true,
            ctx,
            Id::new("signin-secondary"),
        );

        let email_edit = rect(
            email_box.min.x + 10.0,
            email_box.min.y + 6.0,
            email_box.max.x - 10.0,
            email_box.max.y - 6.0,
        );
        let email_resp = ui.put(
            email_edit,
            egui::TextEdit::singleline(&mut self.signin_email)
                .hint_text(
                    egui::RichText::new("name@example.com")
                        .color(c.faint)
                        .font(theme::regular(10.4)),
                )
                .font(theme::regular(10.4))
                .text_color(c.text)
                .frame(false)
                .desired_width(email_edit.width()),
        );
        let pass_edit = rect(
            pass_box.min.x + 10.0,
            pass_box.min.y + 6.0,
            pass_box.max.x - 10.0,
            pass_box.max.y - 6.0,
        );
        let pass_resp = ui.put(
            pass_edit,
            egui::TextEdit::singleline(&mut self.signin_password)
                .hint_text(
                    egui::RichText::new("Password")
                        .color(c.faint)
                        .font(theme::regular(10.4)),
                )
                .font(theme::regular(10.4))
                .text_color(c.text)
                .frame(false)
                .password(true)
                .desired_width(pass_edit.width()),
        );
        match self.signin_focus.take() {
            Some(SignInField::Email) => {
                email_resp.request_focus();
            }
            Some(SignInField::Password) => {
                pass_resp.request_focus();
            }
            _ => {}
        }
    }

    fn draw_signin_step(
        &mut self,
        ui: &mut egui::Ui,
        painter: &Painter,
        c: &Palette,
        pointer: Option<Pos2>,
        ctx: &egui::Context,
    ) {
        let Some(view) = self.signin_view.clone() else {
            return;
        };
        painter.text(
            Pos2::new(42.0, 92.0),
            Align2::LEFT_CENTER,
            "Firefox account",
            theme::medium(15.0),
            c.text,
        );
        let message = mask_emails(view.message.trim());
        if !message.is_empty() {
            theme::paint_wrapped_centered(
                painter,
                195.0,
                138.0,
                &message,
                theme::regular(10.4),
                c.text,
                296.0,
            );
        }

        let mut end = 190.0;
        if view.step == "need_captcha" {
            if let Some((_, texture, size)) = self.signin_captcha.clone() {
                let w = 240.0;
                let h = (w * size[1] as f32 / size[0].max(1) as f32).min(130.0);
                let img = rect(195.0 - w * 0.5, 172.0, 195.0 + w * 0.5, 172.0 + h);
                painter.rect(
                    img.expand(3.0),
                    10.0,
                    Color32::WHITE,
                    Stroke::new(1.0_f32, c.border),
                );
                painter.image(
                    texture.id(),
                    img,
                    Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
                end = 172.0 + h + 16.0;
            }
        }

        if signin_input_step(&view.step) {
            theme::paint_tracked(
                painter,
                Pos2::new(42.0, end + 8.0),
                Align2::LEFT_CENTER,
                signin_input_caption(&view.step),
                theme::medium(7.6),
                c.muted,
                1.3,
            );
            let box_rect = signin_input_rect(end + 18.0);
            paint_signin_input(painter, c, box_rect);
            let edit_rect = rect(
                box_rect.min.x + 10.0,
                box_rect.min.y + 6.0,
                box_rect.max.x - 10.0,
                box_rect.max.y - 6.0,
            );
            let hint = if view.step == "need_captcha" {
                "Characters in the image"
            } else {
                "Code"
            };
            let response = ui.put(
                edit_rect,
                egui::TextEdit::singleline(&mut self.signin_code)
                    .hint_text(
                        egui::RichText::new(hint)
                            .color(c.faint)
                            .font(theme::regular(10.4)),
                    )
                    .font(theme::regular(10.4))
                    .text_color(c.text)
                    .frame(false)
                    .desired_width(edit_rect.width()),
            );
            if self.signin_focus.take() == Some(SignInField::Code) {
                response.request_focus();
            }
            end += 54.0;
        }

        let problem = self.signin_problem(&view);
        if !problem.is_empty() {
            theme::paint_wrapped_centered(
                painter,
                195.0,
                end + 24.0,
                &shorten(&problem, 150),
                theme::regular(9.4),
                c.danger,
                296.0,
            );
        }

        let busy = self.signin_busy;
        let primary = self.signin_primary_rect();
        let primary_label = if view.step == "need_email_link" {
            "I opened the link"
        } else if busy {
            "Checking…"
        } else {
            "Continue"
        };
        paint_signin_button(
            painter,
            c,
            primary,
            primary_label,
            true,
            hover_at(pointer, primary) && !busy,
            !busy,
            ctx,
            Id::new("signin-primary"),
        );
        let secondary = self.signin_secondary_rect();
        paint_signin_button(
            painter,
            c,
            secondary,
            "Cancel",
            false,
            hover_at(pointer, secondary),
            true,
            ctx,
            Id::new("signin-secondary"),
        );
    }

    fn draw_signin_working(
        &self,
        painter: &Painter,
        c: &Palette,
        pointer: Option<Pos2>,
        ctx: &egui::Context,
    ) {
        let message = self
            .signin_view
            .as_ref()
            .map(|view| mask_emails(view.message.trim()))
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| "Signing in".into());
        let time = ctx.input(|input| input.time);
        let dots = match ((time * 2.5) as u64) % 4 {
            0 => "",
            1 => ".",
            2 => "..",
            _ => "...",
        };
        painter.text(
            Pos2::new(42.0, 92.0),
            Align2::LEFT_CENTER,
            "Firefox account",
            theme::medium(15.0),
            c.text,
        );
        theme::paint_wrapped_centered(
            painter,
            195.0,
            164.0,
            &format!("{message}{dots}"),
            theme::regular(11.0),
            c.text,
            296.0,
        );
        if let Some(error) = &self.signin_error {
            theme::paint_wrapped_centered(
                painter,
                195.0,
                204.0,
                &shorten(&mask_emails(error), 150),
                theme::regular(9.4),
                c.danger,
                296.0,
            );
        }
        let secondary = self.signin_secondary_rect();
        paint_signin_button(
            painter,
            c,
            secondary,
            "Cancel",
            false,
            hover_at(pointer, secondary),
            true,
            ctx,
            Id::new("signin-secondary"),
        );
        ctx.request_repaint_after(Duration::from_millis(120));
    }

    fn draw_signin_done(
        &self,
        painter: &Painter,
        c: &Palette,
        pointer: Option<Pos2>,
        ctx: &egui::Context,
    ) {
        painter.text(
            Pos2::new(42.0, 92.0),
            Align2::LEFT_CENTER,
            "Firefox account",
            theme::medium(15.0),
            c.text,
        );
        let center = Pos2::new(195.0, 190.0);
        painter.circle(
            center,
            26.0,
            theme::with_alpha(c.ok, 26),
            Stroke::new(1.4_f32, theme::with_alpha(c.ok, 140)),
        );
        painter.line_segment(
            [
                Pos2::new(center.x - 9.0, center.y + 1.0),
                Pos2::new(center.x - 3.0, center.y + 7.0),
            ],
            Stroke::new(2.2_f32, c.ok),
        );
        painter.line_segment(
            [
                Pos2::new(center.x - 3.0, center.y + 7.0),
                Pos2::new(center.x + 10.0, center.y - 7.0),
            ],
            Stroke::new(2.2_f32, c.ok),
        );
        painter.text(
            Pos2::new(195.0, 248.0),
            Align2::CENTER_CENTER,
            "Account added",
            theme::medium(14.0),
            c.ok,
        );
        theme::paint_wrapped_centered(
            painter,
            195.0,
            274.0,
            "You can connect with Firefox VPN now.",
            theme::regular(9.6),
            c.muted,
            280.0,
        );
        let primary = self.signin_primary_rect();
        paint_signin_button(
            painter,
            c,
            primary,
            "Done",
            true,
            hover_at(pointer, primary),
            true,
            ctx,
            Id::new("signin-primary"),
        );
    }

    fn draw_signin_failed(
        &self,
        painter: &Painter,
        c: &Palette,
        pointer: Option<Pos2>,
        ctx: &egui::Context,
    ) {
        painter.text(
            Pos2::new(42.0, 92.0),
            Align2::LEFT_CENTER,
            "Firefox account",
            theme::medium(15.0),
            c.text,
        );
        painter.text(
            Pos2::new(195.0, 156.0),
            Align2::CENTER_CENTER,
            "Sign-in failed",
            theme::medium(14.0),
            c.danger,
        );
        let detail = self
            .signin_view
            .as_ref()
            .map(|view| self.signin_problem(view))
            .unwrap_or_default();
        let detail = if detail.is_empty() {
            "The account was not added. Try again.".to_string()
        } else {
            detail
        };
        theme::paint_wrapped_centered(
            painter,
            195.0,
            206.0,
            &shorten(&detail, 170),
            theme::regular(9.8),
            theme::mix(c.muted, c.text, 0.35),
            292.0,
        );
        let primary = self.signin_primary_rect();
        paint_signin_button(
            painter,
            c,
            primary,
            "Try again",
            true,
            hover_at(pointer, primary),
            true,
            ctx,
            Id::new("signin-primary"),
        );
        let secondary = self.signin_secondary_rect();
        paint_signin_button(
            painter,
            c,
            secondary,
            "Cancel",
            false,
            hover_at(pointer, secondary),
            true,
            ctx,
            Id::new("signin-secondary"),
        );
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
        let firefox = self.fx_enabled();
        theme::paint_tracked(
            painter,
            Pos2::new(58.0, 37.0),
            Align2::LEFT_CENTER,
            if firefox { "FIREFOX VPN" } else { "PRIVATE TUNNEL" },
            theme::regular(7.0),
            if firefox { c.accent } else { c.muted },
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

        // Firefox mode swaps the violet accent for Firefox orange and, while
        // connecting, the power-button ring becomes a rotating ground with a
        // fox running on it.
        let firefox = self.fx_enabled();
        let fx_colors = foxart::palette(c.dark);
        let accent = c.accent;

        let has_error = self.state == ConnState::Disconnected && self.error_text.is_some();
        let (status, dot_color, status_color) = match self.state {
            ConnState::Disconnected => {
                if has_error {
                    ("CONNECTION FAILED", c.danger, c.danger)
                } else {
                    ("READY TO CONNECT", accent, c.hero_muted)
                }
            }
            ConnState::Connecting => {
                let tone = if firefox { accent } else { c.warn };
                ("CONNECTING", tone, tone)
            }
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

        let chip_text = if self.fx_enabled() {
            format!(
                "{} · {}",
                self.settings.mode.short_label(),
                self.firefox_location_label()
            )
        } else {
            format!(
                "{} · {}",
                self.settings.protocol.short_label(),
                self.settings.ip.short_label()
            )
        };
        let chip_font = theme::medium(7.2);
        let chip_width = theme::tracked_width(painter, &chip_text, chip_font.clone(), 1.0) + 18.0;
        let chip = rect(354.0 - chip_width, 68.0, 354.0, 88.0);
        let chip_border = if firefox {
            theme::mix(c.hero_border, accent, 0.35)
        } else {
            c.hero_border
        };
        let chip_text_color = if firefox { accent } else { c.hero_muted };
        painter.rect(
            chip,
            10.0,
            theme::with_alpha(c.hero_hi, 205),
            Stroke::new(1.0_f32, chip_border),
        );
        theme::paint_tracked(
            painter,
            Pos2::new(chip.max.x - 9.0, 78.0),
            Align2::RIGHT_CENTER,
            &chip_text,
            chip_font,
            chip_text_color,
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
        // Firefox mode uses the brand orange; Aether keeps its bright violet
        // arc on a thin violet ring, like the reference.
        let ring_hue = if firefox {
            accent
        } else if c.dark {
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
                if firefox && self.state == ConnState::Connecting {
                    // Firefox mode: the ring turns into a spinning circular
                    // ground under the fox until the tunnel is connected.
                    foxart::paint_ground(painter, center, RING_R, RING_W, time, &fx_colors);
                } else {
                    let (morph_speed, wave_speed, min_amp) =
                        if self.state == ConnState::Connecting {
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

        if firefox && self.state == ConnState::Connecting {
            // The fox keeps a static spot at the top of the ring; the ground
            // spinning beneath it makes it look like it is running the lap.
            let ground = Pos2::new(center.x, center.y - RING_R);
            foxart::paint_fox(painter, ground, RING_R, time, &fx_colors);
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
                    if self.fx_enabled() {
                        "Starting Firefox VPN…"
                    } else {
                        "Starting Aether…"
                    }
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

        // Firefox mode carries its orange accent into the interactive rows.
        let accent = c.toggle_on;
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

        let labels: [&str; 7] = if self.fx_enabled() {
            [
                "VPN",
                "Server",
                "Transport",
                "IP version",
                "Bypass region",
                "Firefox account",
                "Appearance",
            ]
        } else {
            [
                "VPN",
                "Protocol",
                "Scan mode",
                "IP version",
                "Obfuscation",
                "Quick reconnect",
                "Appearance",
            ]
        };

        for (index, label) in labels.iter().enumerate() {
            let row = row_rect(index);
            let is_appearance = index == APPEARANCE_ROW;
            let enabled = is_appearance || !locked;
            let hovered = enabled && hover_at(pointer, row);
            let cy = row.center().y;

            if !is_appearance {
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

            let label_color = if !is_appearance && locked {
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

            if is_appearance {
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
                continue;
            }

            if let Some(kind) = self.row_menu_kind(index) {
                let values = self.menu_labels(kind);
                let current = self.current_index(kind).min(values.len().saturating_sub(1));
                let value = values.get(current).map(String::as_str).unwrap_or("");
                let open = self.open_menu == Some(kind);
                let value_color = if locked {
                    c.faint
                } else if open {
                    accent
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
                    accent
                } else {
                    c.muted
                };
                draw_chevron(painter, Pos2::new(348.5, cy), open, chevron_color);
                if hovered {
                    ctx.set_cursor_icon(CursorIcon::PointingHand);
                }
            } else if self.fx_enabled() {
                // Firefox account: opens the core's dashboard to sign in.
                let (text, tone) = self.firefox_account_row();
                let value_color = if locked {
                    c.faint
                } else {
                    match tone {
                        AccountRowTone::Muted => c.muted,
                        AccountRowTone::Text => c.text,
                        AccountRowTone::Warn => c.warn,
                        AccountRowTone::Danger => c.danger,
                        AccountRowTone::Accent => accent,
                    }
                };
                painter.text(
                    Pos2::new(340.0, cy),
                    Align2::RIGHT_CENTER,
                    text,
                    theme::regular(10.2),
                    value_color,
                );
                draw_chevron_right(
                    painter,
                    Pos2::new(348.5, cy),
                    if locked { c.faint } else { c.muted },
                );
                if hovered {
                    ctx.set_cursor_icon(CursorIcon::PointingHand);
                }
            } else {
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
        let popup = self.popup_rect(kind);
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

        let labels = self.menu_labels(kind);
        let current = self.current_index(kind);
        let visible = labels.len().min(POPUP_MAX_VISIBLE);
        let max_scroll = labels.len().saturating_sub(visible);
        let scroll = self.popup_scroll.min(max_scroll);
        let accent = c.toggle_on;
        let scroll_hover = max_scroll > 0
            && pointer
                .map(|pos| popup_scroll_hit(popup).contains(pos))
                .unwrap_or(false);
        for display in 0..visible {
            let index = scroll + display;
            let item = popup_item_rect(popup, display);
            let selected = index == current;
            let hovered = !scroll_hover && hover_at(pointer, item);
            if selected {
                painter.rect(
                    item,
                    8.0,
                    theme::with_alpha(accent, 34),
                    Stroke::NONE,
                );
            } else if hovered {
                painter.rect(item, 8.0, c.card_hi, Stroke::NONE);
            }
            painter.text(
                Pos2::new(item.min.x + 12.0, item.center().y),
                Align2::LEFT_CENTER,
                &labels[index],
                theme::regular(10.2),
                c.text,
            );
            let mark = Pos2::new(item.max.x - 12.0, item.center().y);
            if selected {
                painter.circle_filled(mark, 2.6, accent);
            } else if hovered {
                painter.circle_stroke(mark, 2.3, Stroke::new(1.0_f32, c.faint));
            }
            if hovered {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
        }

        // A draggable scrollbar when the list is longer than the popup.
        if max_scroll > 0 {
            let track = popup_scroll_track(popup);
            let thumb = popup_scroll_thumb(track, visible, labels.len(), scroll, max_scroll);
            let dragging = self.popup_scroll_drag.is_some();
            let active = scroll_hover || dragging;
            painter.rect_filled(
                track,
                2.0,
                theme::with_alpha(c.border, if active { 220 } else { 150 }),
            );
            painter.rect_filled(
                thumb,
                2.0,
                theme::with_alpha(accent, if active { 255 } else { 210 }),
            );
            if active {
                ctx.set_cursor_icon(if dragging {
                    CursorIcon::Grabbing
                } else {
                    CursorIcon::ResizeVertical
                });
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

fn draw_chevron_right(painter: &Painter, center: Pos2, color: Color32) {
    painter.line_segment(
        [
            Pos2::new(center.x - 1.8, center.y - 4.0),
            Pos2::new(center.x + 2.2, center.y),
        ],
        Stroke::new(1.3_f32, color),
    );
    painter.line_segment(
        [
            Pos2::new(center.x + 2.2, center.y),
            Pos2::new(center.x - 1.8, center.y + 4.0),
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
        let fx_events: Vec<FxEvent> = self.fx_events_rx.try_iter().collect();
        for event in fx_events {
            self.handle_fx_event(event, ctx);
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

        self.ensure_firefox_core(ctx);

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
            .fill(theme::palette_for(self.effective_dark, self.fx_enabled()).window)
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

#[cfg(test)]
mod tests {
    use super::{
        mask_email, mask_emails, popup_rect_for_row, popup_scroll_from_pointer, popup_scroll_hit,
        popup_scroll_thumb, popup_scroll_track, rect,
    };

    #[test]
    fn masks_only_part_of_an_email() {
        assert_eq!(mask_email("user@example.com"), "us••@example.com");
        assert_eq!(mask_email("jane.doe@example.com"), "ja•••@example.com");
        assert_eq!(mask_email("bob@example.com"), "bo•@example.com");
        assert_eq!(mask_email("jo@example.com"), "j•@example.com");
        assert_eq!(mask_email("a@example.com"), "•@example.com");
    }

    #[test]
    fn masks_emails_inside_a_sentence_and_keeps_punctuation() {
        assert_eq!(
            mask_emails("We sent a link to jane.doe@example.com, check your inbox."),
            "We sent a link to ja•••@example.com, check your inbox."
        );
    }

    #[test]
    fn scrollbar_thumb_and_drag_cover_the_whole_server_list() {
        let popup = popup_rect_for_row(1, 9);
        let track = popup_scroll_track(popup);
        let top = popup_scroll_thumb(track, 9, 36, 0, 27);
        let bottom = popup_scroll_thumb(track, 9, 36, 27, 27);
        assert!((top.min.y - track.min.y).abs() < 0.01);
        assert!((bottom.max.y - track.max.y).abs() < 0.01);
        assert!(top.height() >= 20.0 && top.height() < track.height());
        assert_eq!(
            popup_scroll_from_pointer(track, top.height(), 0.0, track.min.y, 27),
            0
        );
        assert_eq!(
            popup_scroll_from_pointer(track, top.height(), 0.0, track.max.y, 27),
            27
        );
        let mid = popup_scroll_from_pointer(
            track,
            top.height(),
            top.height() * 0.5,
            track.center().y,
            27,
        );
        assert!(mid > 0 && mid < 27);
        let hit = popup_scroll_hit(popup);
        assert!(hit.contains(track.center()));
        assert!(hit.min.x <= popup.max.x - 14.0 + 0.01);
    }

    #[test]
    fn short_dropdown_has_no_scrollable_range() {
        let track = rect(350.0, 100.0, 354.0, 300.0);
        let thumb = popup_scroll_thumb(track, 5, 5, 0, 0);
        assert!((thumb.min.y - track.min.y).abs() < 0.01);
        assert!((thumb.max.y - track.max.y).abs() < 0.01);
        assert_eq!(popup_scroll_from_pointer(track, thumb.height(), 0.0, 150.0, 0), 0);
    }
}

