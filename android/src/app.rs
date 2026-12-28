//! Single-page phone-style interface for Aether VPN on Android.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Id, LayerId, Order, Painter, Pos2, Rect, Shape, Stroke,
    Vec2,
};

use crate::bridge::{self, Status, open_url};
use crate::firefox::{self, AccountInfo, FxEvent, FxLocation, SignInView};
use crate::foxart;
use crate::settings::{
    Appearance, BypassRegion, FirefoxIp, FirefoxTransport, IpMode, Noize, Protocol, ScanMode,
    Settings, VpnMode, FIREFOX_DIR,
};
use crate::theme::{self, Palette};
use crate::{DESIGN_H, DESIGN_W};

const RING_BASE_R: f32 = 41.0;
const POPUP_ITEM_H: f32 = 28.0;
const POPUP_MAX_VISIBLE: usize = 9;
/// Row that always holds the Appearance segmented control in both modes.
const APPEARANCE_ROW: usize = 6;
const ROW_COUNT: usize = 7;
const LANDSCAPE_DESIGN_W: f32 = 760.0;
const LANDSCAPE_DESIGN_H: f32 = 360.0;
const PORTRAIT_DESIGN_H: f32 = 520.0;
const LANDSCAPE_RATIO: f32 = 1.25;
/// Smallest comfortable canvas for each layout mode. The safe area always
/// fits at least this box (the scale below absorbs the rest), so split-screen
/// and freeform sizes keep every card, row and label inside the window.
const STACK_MIN_W: f32 = 292.0;
const STACK_MIN_H: f32 = 436.0;
const COLS_MIN_W: f32 = 540.0;
const COLS_MIN_H: f32 = 316.0;

fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
    Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1))
}

fn is_landscape(w: f32, h: f32) -> bool {
    w > h * LANDSCAPE_RATIO
}

/// Physical pixels per design unit. One design unit stays close to one dp:
/// portrait pages fit 390 units across the safe width, landscape pages fit
/// the hero and options cards side by side in 760 units. The result is
/// clamped so tiny windows still shrink to fit and huge panels do not blow
/// up.
fn design_ppp(w_px: f32, h_px: f32, insets: [f32; 4]) -> f32 {
    let avail_w = (w_px - insets[0] - insets[2]).max(1.0);
    let avail_h = (h_px - insets[1] - insets[3]).max(1.0);
    let raw = if is_landscape(avail_w, avail_h) {
        (avail_w / LANDSCAPE_DESIGN_W).min(avail_h / LANDSCAPE_DESIGN_H)
    } else {
        (avail_w / DESIGN_W).min(avail_h / PORTRAIT_DESIGN_H)
    };
    raw.clamp(0.25, 6.0)
}

/// Page geometry in design units, relative to the top-left of the safe area.
/// Portrait stacks the two cards; landscape puts them side by side. Every
/// coordinate used by the painters is derived from these rectangles, so the
/// page adapts to any screen size, density, notch and orientation.
#[derive(Clone, Copy)]
struct Layout {
    h: f32,
    left: f32,
    right: f32,
    header_y: f32,
    hero: Rect,
    power_center: Pos2,
    ring_r: f32,
    status_y: f32,
    hint_y: f32,
    value_y: f32,
    label_y: f32,
    options: Rect,
    title_y: f32,
    rows_y: f32,
    row_h: f32,
}

impl Layout {
    fn for_safe(safe: Rect) -> Layout {
        let w = safe.width().max(1.0);
        let h = safe.height().max(1.0);
        let landscape = is_landscape(w, h);
        let left;
        let right;
        let header_y;
        let hero;
        let options;

        if landscape {
            let margin = (w * 0.025).clamp(12.0, 18.0);
            header_y = (h * 0.03).clamp(8.0, 14.0);
            let top = header_y + 43.0;
            let bottom = (h * 0.04).clamp(12.0, 22.0);
            let gap = (w * 0.025).clamp(12.0, 24.0);
            let col_w = ((w - margin * 2.0 - gap) * 0.5).max(100.0);
            let card_bottom = (h - bottom).max(top + 150.0);
            left = margin;
            right = w - margin;
            hero = rect(left, top, left + col_w, card_bottom);
            options = rect(left + col_w + gap, top, right, card_bottom);
        } else {
            // Keep only a small side margin so the cards fill the screen
            // width instead of leaving wide empty bands on the left and right.
            let margin = (w * 0.03).clamp(10.0, 14.0);
            left = margin;
            right = (w - margin).max(left + 180.0);
            let extra = (h - DESIGN_H).max(0.0);
            header_y = 12.0 + (extra * 0.03).min(10.0);
            let top = header_y + 43.0;
            let bottom = 16.0 + (extra * 0.02).min(10.0);
            let gap = 12.0 + (extra * 0.02).min(10.0);
            let available = (h - top - bottom - gap).max(1.0);
            // Give the options card enough height for its seven rows, then
            // let the hero take the rest (within comfortable limits).
            let min_hero = 150.0;
            let min_options = 200.0;
            let hero_h = if available >= min_hero + min_options {
                (available * 0.47)
                    .clamp(min_hero, 430.0)
                    .min(available - min_options)
            } else {
                available * 0.47
            };
            hero = rect(left, top, right, top + hero_h);
            options = rect(
                left,
                top + hero_h + gap,
                right,
                (h - bottom).max(top + hero_h + gap),
            );
        }

        // Hero internals: status at the top, rates pinned to the bottom and
        // the power button centred between them. The ring shrinks on compact
        // cards so it never collides with the status row or the hint.
        let status_y = hero.min.y + 22.0;
        let label_y = hero.max.y - 26.0;
        let value_y = label_y - 23.0;
        let hint_y = value_y - 36.0;
        let gap_v = (hint_y - status_y).max(40.0);
        let ring_cap = ((gap_v - 16.0) * 0.5).max(20.0);
        let ring_r = (RING_BASE_R + (hero.height() - 220.0).max(0.0) * 0.10)
            .min(58.0)
            .min(ring_cap)
            .max(19.0);
        let center_y = ((status_y + hint_y) * 0.5)
            .max(status_y + ring_r + 4.0)
            .min(hint_y - ring_r - 4.0);
        let power_center = Pos2::new(hero.center().x, center_y);

        // Options internals: rows grow up to a comfortable touch height and
        // are centred vertically when the card has spare room.
        let title_y = options.min.y + 19.0;
        let rows_top = title_y + 15.0;
        let rows_bottom = options.max.y - 8.0;
        let avail_rows = (rows_bottom - rows_top).max(ROW_COUNT as f32 * 21.0);
        let row_h = (avail_rows / ROW_COUNT as f32).clamp(21.0, 60.0);
        let rows_total = row_h * ROW_COUNT as f32;
        let rows_y = rows_top + ((avail_rows - rows_total) * 0.5).max(0.0);

        Layout {
            h,
            left,
            right,
            header_y,
            hero,
            power_center,
            ring_r,
            status_y,
            hint_y,
            value_y,
            label_y,
            options,
            title_y,
            rows_y,
            row_h,
        }
    }

    fn github_rect(&self) -> Rect {
        rect(
            self.right - 58.0,
            self.header_y,
            self.right - 30.0,
            self.header_y + 28.0,
        )
    }

    fn power_rect(&self) -> Rect {
        let r = self.ring_r + 10.0;
        Rect::from_center_size(self.power_center, Vec2::splat(r * 2.0))
    }

    fn row_rect(&self, index: usize) -> Rect {
        let y0 = self.rows_y + index as f32 * self.row_h;
        rect(
            self.options.min.x + 10.0,
            y0,
            self.options.max.x - 10.0,
            y0 + self.row_h,
        )
    }

    fn toggle_rect(&self, index: usize) -> Rect {
        let cy = self.row_rect(index).center().y;
        let x1 = self.options.max.x - 14.0;
        rect(x1 - 32.0, cy - 9.0, x1, cy + 9.0)
    }

    fn appearance_control_rect(&self) -> Rect {
        let row = self.row_rect(APPEARANCE_ROW);
        let cy = row.center().y;
        let control_w = (row.width() * 0.5).clamp(132.0, 176.0);
        rect(
            row.max.x - 2.0 - control_w,
            cy - 11.0,
            row.max.x - 2.0,
            cy + 11.0,
        )
    }

    fn appearance_seg_rect(&self, index: usize) -> Rect {
        let control = self.appearance_control_rect();
        let seg_w = control.width() / 3.0;
        let x0 = control.min.x + index as f32 * seg_w;
        rect(x0, control.min.y, x0 + seg_w, control.max.y)
    }

    fn popup_rect(&self, kind: MenuKind, visible_count: usize) -> Rect {
        let count = visible_count as f32;
        let height = 8.0 + count * POPUP_ITEM_H;
        let row = self.row_rect(kind.row());
        let width = (row.width() * 0.58).clamp(156.0, 204.0);
        let x1 = row.max.x - 2.0;
        let x0 = (x1 - width).max(self.options.min.x + 2.0);
        let top = 6.0;
        let bottom = self.h - 6.0;
        let below = row.max.y + 4.0;
        let y0 = if below + height <= bottom {
            below
        } else if row.min.y - 4.0 - height >= top {
            row.min.y - 4.0 - height
        } else {
            below
        };
        let y0 = y0.clamp(top, (bottom - height).max(top));
        rect(x0, y0, x1, y0 + height)
    }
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum AccountRowTone {
    Muted,
    Text,
    Warn,
    Danger,
    Accent,
}

/// Sign-in page geometry inside its 390x568 design box.
fn signin_back_rect() -> Rect {
    rect(20.0, 13.0, 48.0, 41.0)
}

fn signin_card_rect() -> Rect {
    rect(20.0, 56.0, 370.0, 548.0)
}

fn signin_input_rect(y: f32) -> Rect {
    rect(42.0, y, 348.0, y + 36.0)
}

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

/// Masks the middle of an email address: `jane.doe@example.com` -> `ja•••@example.com`.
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

fn paint_signin_input(painter: &Painter, c: &Palette, box_rect: Rect, focused: bool) {
    let border = if focused {
        c.accent
    } else {
        c.border
    };
    painter.rect(
        box_rect,
        12.0,
        c.card_hi,
        Stroke::new(1.0_f32, border),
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

/// Draws one custom sign-in text field (the app paints its own inputs so it
/// works with the Android soft keyboard and the scaled page layout).
#[allow(clippy::too_many_arguments)]
fn paint_signin_field(
    painter: &Painter,
    c: &Palette,
    box_rect: Rect,
    value: &str,
    hint: &str,
    focused: bool,
    password: bool,
    ctx: &egui::Context,
    _id: Id,
) {
    paint_signin_input(painter, c, box_rect, focused);
    let font = theme::regular(10.4);
    let display = if password {
        "•".repeat(value.chars().count())
    } else {
        value.to_string()
    };
    let inner_left = box_rect.min.x + 12.0;
    let inner_right = box_rect.max.x - 12.0;
    let available = (inner_right - inner_left).max(10.0);
    let clip = rect(
        box_rect.min.x + 6.0,
        box_rect.min.y + 2.0,
        box_rect.max.x - 6.0,
        box_rect.max.y - 2.0,
    );
    let clipped = painter.with_clip_rect(clip);
    let cy = box_rect.center().y;
    if display.is_empty() {
        if focused || !hint.is_empty() {
            painter.text(
                Pos2::new(inner_left, cy),
                Align2::LEFT_CENTER,
                hint,
                font.clone(),
                if focused { c.muted } else { c.faint },
            );
        }
    } else {
        let width = theme::text_width(painter, &display, font.clone());
        let offset = (width - available).max(0.0);
        let x = inner_left - offset;
        clipped.text(
            Pos2::new(x, cy),
            Align2::LEFT_CENTER,
            &display,
            font.clone(),
            c.text,
        );
        if focused {
            let time = ctx.input(|input| input.time);
            let blink = ((time * 2.0) % 1.0) < 0.58;
            if blink {
                let cursor_x = (x + width + 1.0).min(inner_right);
                clipped.line_segment(
                    [
                        Pos2::new(cursor_x, cy - 8.0),
                        Pos2::new(cursor_x, cy + 8.0),
                    ],
                    Stroke::new(1.2_f32, c.accent),
                );
            }
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }
    if focused && display.is_empty() {
        let time = ctx.input(|input| input.time);
        if ((time * 2.0) % 1.0) < 0.58 {
            clipped.line_segment(
                [
                    Pos2::new(inner_left + 0.5, cy - 8.0),
                    Pos2::new(inner_left + 0.5, cy + 8.0),
                ],
                Stroke::new(1.2_f32, c.accent),
            );
        }
        ctx.request_repaint_after(Duration::from_millis(120));
    }
}

fn popup_item_rect(popup: Rect, index: usize) -> Rect {
    let y0 = popup.min.y + 4.0 + index as f32 * POPUP_ITEM_H;
    rect(popup.min.x + 4.0, y0, popup.max.x - 4.0, y0 + POPUP_ITEM_H)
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

fn format_uptime(seconds: u64) -> String {
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let secs = seconds % 60;
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes:02}:{secs:02}")
    }
}

fn rate_parts(bytes_per_sec: f64) -> (String, &'static str) {
    let value = bytes_per_sec.max(0.0);
    if value >= 1_000_000_000.0 {
        (format!("{:.2}", value / 1_000_000_000.0), "GB/s")
    } else if value >= 1_000_000.0 {
        let mb = value / 1_000_000.0;
        let number = if mb < 100.0 {
            format!("{mb:.1}")
        } else {
            format!("{mb:.0}")
        };
        (number, "MB/s")
    } else {
        let kb = value / 1_000.0;
        let number = if kb < 100.0 {
            format!("{kb:.1}")
        } else {
            format!("{kb:.0}")
        };
        (number, "KB/s")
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

fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) * 0.5
    }
}

const INTRO_CIRCLE_DP: f32 = 108.0;
/// Android 12+ system splashes show the icon on a 160dp disc and mask the
/// 240dp mark box to it; matching that makes the splash hand-over invisible.
const INTRO_SPLASH_CIRCLE_DP: f32 = 160.0;
const INTRO_SPLASH_GLYPH_DP: f32 = 240.0;
const INTRO_SMALL_GLYPH_DP: f32 = 129.6;
/// Wait for the system splash to hand over for at most this long.
const INTRO_SPLASH_WAIT_MS: u64 = 500;
/// The Android launch cover shows the badge while the GL surface warms up,
/// so the native intro keeps the badge for a short beat, fades it out
/// completely, and only then reveals the page.
const INTRO_LOGO_HOLD_MS: f32 = 30.0;
const INTRO_LOGO_OUT_MS: f32 = 80.0;
const INTRO_REVEAL_MS: f32 = 180.0;
const INTRO_SLIDE: f32 = 12.0;
/// Cap for a single animation step so a slow startup frame can never make
/// the opening jump ahead; the motion stays smooth even on weak devices.
const INTRO_MAX_STEP_MS: f32 = 34.0;

struct LogoVisual {
    alpha: f32,
    scale: f32,
}

struct IntroVisual {
    overlay: f32,
    slide: f32,
    interactive: bool,
    logo: Option<LogoVisual>,
    /// Paint the page once behind the opaque cover now to warm up the font
    /// atlas and textures while nothing is visible.
    warm_page: bool,
}

struct Intro {
    wait_for_splash: bool,
    hold_ms: f32,
    logo_out_ms: f32,
    reveal_ms: f32,
    started: Option<Instant>,
    ready_at: Option<Instant>,
    last_update: Option<Instant>,
    anim_ms: f32,
    reveal_start_ms: Option<f32>,
    done: bool,
}

impl Intro {
    fn new(animator_scale: f32, wait_for_splash: bool) -> Intro {
        let scale = if animator_scale.is_finite() {
            animator_scale.clamp(0.0, 3.0)
        } else {
            1.0
        };
        Intro {
            wait_for_splash,
            hold_ms: INTRO_LOGO_HOLD_MS * scale,
            logo_out_ms: INTRO_LOGO_OUT_MS * scale,
            reveal_ms: INTRO_REVEAL_MS * scale,
            started: None,
            ready_at: None,
            last_update: None,
            anim_ms: 0.0,
            reveal_start_ms: None,
            done: scale <= 0.01,
        }
    }

    fn waiting_for_splash(&self) -> bool {
        self.wait_for_splash && !self.done && self.started.is_none()
    }

    /// The animation starts once the first frames have been presented and,
    /// on Android 12+, the system splash has handed over (with a short
    /// fallback timeout). Time advances in small clamped steps so a slow
    /// frame never makes the animation skip ahead.
    fn advance(&mut self, now: Instant, frames_ready: bool, splash_active: bool) {
        if self.done {
            return;
        }
        if self.started.is_none() {
            if !frames_ready {
                return;
            }
            if self.wait_for_splash {
                let ready = *self.ready_at.get_or_insert(now);
                let timed_out = now.saturating_duration_since(ready)
                    >= Duration::from_millis(INTRO_SPLASH_WAIT_MS);
                if splash_active && !timed_out {
                    return;
                }
            }
            self.started = Some(now);
            self.last_update = Some(now);
            return;
        }
        let last = self.last_update.unwrap_or(now);
        let dt_ms = now.saturating_duration_since(last).as_secs_f32() * 1000.0;
        self.last_update = Some(now);
        self.anim_ms += dt_ms.clamp(0.0, INTRO_MAX_STEP_MS);

        let reveal_at = self.hold_ms + self.logo_out_ms;
        if self.reveal_start_ms.is_none() && self.anim_ms >= reveal_at {
            self.reveal_start_ms = Some(reveal_at);
        }
        if self.anim_ms >= reveal_at + self.reveal_ms {
            self.done = true;
        }
    }

    fn visual(&self) -> IntroVisual {
        if self.done {
            return IntroVisual {
                overlay: 0.0,
                slide: 0.0,
                interactive: true,
                logo: None,
                warm_page: false,
            };
        }
        let reveal = self
            .reveal_start_ms
            .map(|start| ((self.anim_ms - start) / self.reveal_ms.max(0.01)).clamp(0.0, 1.0));
        let (overlay, slide) = match reveal {
            None => (1.0, INTRO_SLIDE),
            Some(t) => (
                1.0 - ease_in_out_cubic(t),
                INTRO_SLIDE * (1.0 - ease_out_cubic(t)),
            ),
        };
        let pre_ms = self.hold_ms + self.logo_out_ms;
        let logo = if self.anim_ms < pre_ms {
            let (alpha, scale) = if self.anim_ms < self.hold_ms {
                // Frame one and the hold show the full badge: the launch
                // cover just showed the identical badge, so the swap is
                // invisible.
                (1.0, 1.0)
            } else {
                let q = if self.logo_out_ms > 0.01 {
                    ((self.anim_ms - self.hold_ms) / self.logo_out_ms).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let eased = q * q * q;
                (1.0 - eased, 1.0 + 0.05 * eased)
            };
            Some(LogoVisual { alpha, scale })
        } else {
            None
        };
        // The badge is fully faded out before the page starts to appear, so
        // the two never overlap.
        let warm_page = self.started.is_some()
            && self.reveal_start_ms.is_none()
            && self.anim_ms >= self.hold_ms * 0.5;
        IntroVisual {
            overlay,
            slide,
            interactive: reveal.map(|t| t >= 0.6).unwrap_or(false),
            logo,
            warm_page,
        }
    }
}

pub struct App {
    data_dir: PathBuf,
    settings: Settings,
    startup_error: Option<String>,
    state: ConnState,
    state_since: Instant,
    pulse_at: Option<Instant>,
    ripples: Vec<Ripple>,
    stage: String,
    error_text: Option<String>,
    rates: (f64, f64),
    connected_at: Option<Instant>,
    uptime: u64,
    open_menu: Option<MenuKind>,
    popup_scroll: usize,
    popup_drag_y: Option<f32>,
    popup_drag_start_y: Option<f32>,
    popup_drag_acc: f32,
    popup_drag_moved: bool,
    fx_core_started: bool,
    fx_stopping: Option<std::thread::JoinHandle<()>>,
    fx_ready: bool,
    fx_error: Option<String>,
    fx_accounts: Vec<AccountInfo>,
    fx_locations: Vec<FxLocation>,
    fx_locations_loading: bool,
    fx_locations_done: bool,
    fx_locations_next_try: Instant,
    fx_last_start: Option<Instant>,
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
    effective_dark: bool,
    applied_firefox: bool,
    system_dark: bool,
    last_theme_check: Instant,
    last_status_poll: Instant,
    last_insets_poll: Instant,
    last_prepare: Instant,
    created_at: Instant,
    guard_until: Option<Instant>,
    insets: [f32; 4],
    screen_px: [f32; 2],
    ime_px: f32,
    density: f32,
    layout: Layout,
    logo: egui::TextureHandle,
    github: egui::TextureHandle,
    splash_mark: egui::TextureHandle,
    badge_circle_dp: f32,
    badge_glyph_dp: f32,
    badge_ring: bool,
    intro: Intro,
    frames_drawn: u32,
    first_presented: bool,
    page_warmed: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, data_dir: PathBuf) -> App {
        let settings = Settings::load(&data_dir);
        bridge::prepare();
        let (api_level, animator_scale) = bridge::launch_config();
        let modern_splash = api_level >= 31;
        let badge_circle_dp = if modern_splash {
            INTRO_SPLASH_CIRCLE_DP
        } else {
            INTRO_CIRCLE_DP
        };
        let badge_glyph_dp = if modern_splash {
            INTRO_SPLASH_GLYPH_DP
        } else {
            INTRO_SMALL_GLYPH_DP
        };
        let badge_ring = !modern_splash;
        let system_dark = bridge::is_system_dark();
        let effective_dark = match settings.appearance {
            Appearance::System => system_dark,
            Appearance::Dark => true,
            Appearance::Light => false,
        };
        let firefox = settings.mode == VpnMode::Firefox;
        let (fx_events_tx, fx_events_rx) = mpsc::channel();
        let ctx = &cc.egui_ctx;
        ctx.options_mut(|options| options.zoom_with_keyboard = false);
        theme::apply(ctx, effective_dark, firefox);

        let icon = image::load_from_memory(include_bytes!("../../assets/icon.png"))
            .expect("embedded app icon")
            .to_rgba8();
        let logo_size = [icon.width() as usize, icon.height() as usize];
        let color_image = egui::ColorImage::from_rgba_unmultiplied(logo_size, icon.as_raw());
        let logo = ctx.load_texture("aether-logo", color_image, egui::TextureOptions::LINEAR);

        let github_icon = image::load_from_memory(include_bytes!("../../assets/github.png"))
            .expect("embedded github icon")
            .to_rgba8();
        let github_size = [github_icon.width() as usize, github_icon.height() as usize];
        let github_image =
            egui::ColorImage::from_rgba_unmultiplied(github_size, github_icon.as_raw());
        let github = ctx.load_texture("github-mark", github_image, egui::TextureOptions::LINEAR);

        let mut mark = image::load_from_memory(include_bytes!(
            "../app/src/main/res/mipmap-xxxhdpi/ic_launcher_foreground.png"
        ))
        .expect("embedded splash mark")
        .to_rgba8();
        if modern_splash {
            // Android 12+ masks the 240dp icon box to a 160dp disc; apply the
            // same clip so the native badge matches the system splash pixel
            // for pixel (the accent dot falls outside the disc).
            let scale = mark.width().max(mark.height()) as f32 / 256.0;
            let cx = 128.0 * scale;
            let cy = 128.0 * scale;
            let radius = 85.333 * scale;
            let radius_sq = radius * radius;
            for y in 0..mark.height() {
                for x in 0..mark.width() {
                    let dx = x as f32 + 0.5 - cx;
                    let dy = y as f32 + 0.5 - cy;
                    if dx * dx + dy * dy > radius_sq {
                        mark.get_pixel_mut(x, y).0[3] = 0;
                    }
                }
            }
        }
        let mark_size = [mark.width() as usize, mark.height() as usize];
        let mark_image = egui::ColorImage::from_rgba_unmultiplied(mark_size, mark.as_raw());
        let splash_mark = ctx.load_texture("splash-mark", mark_image, egui::TextureOptions::LINEAR);

        let (l, t, r, b, w, h, density, ime_px) = bridge::insets();
        // Set the render scale before the first frame so the font atlas is
        // built once at the right density (no runtime atlas rebuild).
        if w > 100.0 && h > 100.0 {
            ctx.set_pixels_per_point(design_ppp(w, h, [l, t, r, b]));
        }
        let now = Instant::now();
        let mut app = App {
            data_dir,
            settings,
            startup_error: None,
            state: ConnState::Disconnected,
            state_since: now,
            pulse_at: None,
            ripples: Vec::new(),
            stage: String::new(),
            error_text: None,
            rates: (0.0, 0.0),
            connected_at: None,
            uptime: 0,
            open_menu: None,
            popup_scroll: 0,
            popup_drag_y: None,
            popup_drag_start_y: None,
            popup_drag_acc: 0.0,
            popup_drag_moved: false,
            fx_core_started: false,
            fx_stopping: None,
            fx_ready: false,
            fx_error: None,
            fx_accounts: Vec::new(),
            fx_locations: Vec::new(),
            fx_locations_loading: false,
            fx_locations_done: false,
            fx_locations_next_try: now,
            fx_last_start: None,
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
            effective_dark,
            applied_firefox: firefox,
            system_dark,
            last_theme_check: now,
            last_status_poll: now,
            last_insets_poll: now,
            last_prepare: now,
            created_at: now,
            guard_until: None,
            insets: [l, t, r, b],
            screen_px: [w, h],
            ime_px,
            density,
            layout: Layout::for_safe(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(DESIGN_W, DESIGN_H),
            )),
            logo,
            github,
            splash_mark,
            badge_circle_dp,
            badge_glyph_dp,
            badge_ring,
            intro: Intro::new(animator_scale, modern_splash),
            frames_drawn: 0,
            first_presented: false,
            page_warmed: false,
        };
        app.apply_bars();
        let _ = app.write_args();
        app.poll_status();
        app
    }

    fn build_args(&self) -> Vec<String> {
        let s = &self.settings;
        let mut args: Vec<String> = Vec::new();
        args.push(s.protocol.flag().into());
        args.push(s.ip.flag().into());
        args.push("--scan".into());
        args.push(s.scan.arg().into());
        if let Some(noize) = s.noize.arg() {
            args.push("--noize".into());
            args.push(noize.into());
        }
        args.push(if s.quick_reconnect {
            "--quick-reconnect".into()
        } else {
            "--no-quick-reconnect".into()
        });
        args
    }

    fn write_args(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.data_dir)
            .map_err(|err| format!("Could not prepare the data folder: {err}"))?;
        let path = self.data_dir.join("aether-args.txt");
        std::fs::write(&path, self.build_args().join("\n"))
            .map_err(|err| format!("Could not write the tunnel settings: {err}"))
    }

    fn persist_settings(&self) {
        self.settings.save(&self.data_dir);
        let _ = self.write_args();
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

    fn apply_bars(&self) {
        let c = theme::palette_for(self.effective_dark, self.fx_enabled());
        let rgb = ((c.window.r() as u32) << 16)
            | ((c.window.g() as u32) << 8)
            | (c.window.b() as u32);
        bridge::set_system_bars(self.effective_dark, rgb);
    }

    fn sync_theme(&mut self, ctx: &egui::Context) {
        let dark = match self.settings.appearance {
            Appearance::System => {
                self.system_dark = bridge::is_system_dark();
                self.system_dark
            }
            Appearance::Dark => true,
            Appearance::Light => false,
        };
        let firefox = self.fx_enabled();
        if dark != self.effective_dark || firefox != self.applied_firefox {
            self.effective_dark = dark;
            self.applied_firefox = firefox;
            theme::apply(ctx, dark, firefox);
            self.apply_bars();
        }
    }

    fn fx_enabled(&self) -> bool {
        self.settings.mode == VpnMode::Firefox
    }

    fn firefox_dir(&self) -> PathBuf {
        self.data_dir.join(FIREFOX_DIR)
    }

    fn firefox_api(&self) -> Option<(u16, String)> {
        let port = bridge::firefox_api_port()?;
        let token = firefox::read_token(&self.firefox_dir())?;
        Some((port, token))
    }

    fn set_appearance(&mut self, ctx: &egui::Context, mode: Appearance) {
        if self.settings.appearance == mode {
            return;
        }
        self.settings.appearance = mode;
        self.persist_settings();
        self.sync_theme(ctx);
    }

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
        self.layout.popup_rect(kind, self.popup_visible(kind))
    }

    fn open_menu_at(&mut self, kind: MenuKind) {
        let label_count = self.menu_labels(kind).len();
        let visible = label_count.min(POPUP_MAX_VISIBLE);
        let max_scroll = label_count.saturating_sub(visible);
        let current = self.current_index(kind).min(label_count.saturating_sub(1));
        self.popup_scroll = current.saturating_sub(visible / 2).min(max_scroll);
        self.popup_drag_y = None;
        self.popup_drag_start_y = None;
        self.popup_drag_acc = 0.0;
        self.popup_drag_moved = false;
        self.open_menu = Some(kind);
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

    fn apply_menu_choice(&mut self, ctx: &egui::Context, kind: MenuKind, index: usize) {
        let mut firefox_changed = false;
        match kind {
            MenuKind::Mode => {
                if let Some(value) = VpnMode::ALL.get(index) {
                    if self.settings.mode != *value {
                        self.settings.mode = *value;
                        self.error_text = None;
                        if *value == VpnMode::Aether {
                            self.stop_firefox_core_async();
                        } else {
                            self.fx_locations_done = false;
                            self.fx_locations_loading = false;
                            self.fx_locations_next_try = Instant::now();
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
        self.sync_theme(ctx);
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

    fn firefox_failure_text(&self) -> String {
        if let Some((api_port, token)) = self.firefox_api() {
            if let Ok(status) = firefox::api_status(api_port, &token) {
                let failure = status["connect_failure"].as_str().unwrap_or("");
                if !failure.is_empty() {
                    let detail = status["proxy"]["wake_error"].as_str().unwrap_or("");
                    return shorten(&firefox::failure_message(failure, detail), 120);
                }
            }
        }
        "Firefox VPN could not connect. Check your account and try again.".into()
    }

    fn push_firefox_settings(&mut self) {
        if !self.fx_enabled() || !self.fx_ready {
            return;
        }
        let Some((api_port, token)) = self.firefox_api() else {
            return;
        };
        let _ = firefox::push_settings(api_port, &token, &self.settings);
    }

    fn refresh_firefox_accounts(&mut self) {
        let Some((api_port, token)) = self.firefox_api() else {
            return;
        };
        if let Ok(accounts) = firefox::fetch_accounts(api_port, &token) {
            if accounts != self.fx_accounts {
                self.fx_accounts = accounts;
            }
        }
    }

    fn start_firefox_locations_fetch(&mut self, ctx: &egui::Context) {
        let Some((api_port, token)) = self.firefox_api() else {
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

    /// Keeps the in-process Go core running while Firefox mode is selected,
    /// waits for its dashboard API, pushes our settings and polls accounts
    /// and the server list.
    fn ensure_firefox_core(&mut self, ctx: &egui::Context) {
        if !self.fx_enabled() {
            return;
        }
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
        if !self.fx_core_started {
            let can_start = self
                .fx_last_start
                .map(|at| at.elapsed() >= Duration::from_millis(1200))
                .unwrap_or(true);
            if !can_start {
                ctx.request_repaint_after(Duration::from_millis(200));
                return;
            }
            self.fx_last_start = Some(Instant::now());
            match bridge::firefox_start(false) {
                Ok(()) => {
                    self.fx_core_started = true;
                    self.fx_ready = false;
                    self.fx_error = None;
                }
                Err(err) => {
                    self.fx_core_started = false;
                    self.fx_error = Some(shorten(&format!("Firefox engine: {err}"), 120));
                    ctx.request_repaint_after(Duration::from_millis(800));
                    return;
                }
            }
        }
        if !self.fx_ready {
            if let Some((api_port, token)) = self.firefox_api() {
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

    fn stop_firefox_core_async(&mut self) {
        let was_running = self.fx_core_started || self.fx_ready;
        self.reset_firefox_state();
        self.fx_core_started = false;
        if was_running {
            if let Ok(worker) = std::thread::Builder::new()
                .name("fx-stop".into())
                .spawn(bridge::firefox_stop)
            {
                self.fx_stopping = Some(worker);
            }
        }
    }

    fn reset_firefox_state(&mut self) {
        self.fx_ready = false;
        self.fx_error = None;
        self.fx_accounts.clear();
        self.fx_last_start = None;
        self.fx_last_account_poll = None;
        self.fx_locations_loading = false;
        self.fx_locations_done = false;
        self.fx_locations.clear();
        self.reset_signin();
    }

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
        bridge::set_secure_screen(true);
        bridge::keyboard(true);
    }

    fn reset_signin(&mut self) {
        let was_open = self.signin_open;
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
        if was_open {
            bridge::keyboard(false);
            bridge::set_secure_screen(false);
        }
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
        bridge::keyboard(true);
        ctx.request_repaint();
    }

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
                self.signin_error = Some("Enter your Firefox account email and password.".into());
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
            bridge::keyboard(false);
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
            bridge::keyboard(false);
            let tx = self.fx_events_tx.clone();
            let wake = ctx.clone();
            let spawned = std::thread::Builder::new()
                .name("fx-signin".into())
                .spawn(move || {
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
            bridge::keyboard(true);
        } else if view.finished() || view.step == "working" {
            self.signin_focus = None;
            bridge::keyboard(false);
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
            Some((_, _, size)) => (240.0 * size[1] as f32 / size[0].max(1) as f32).min(130.0),
            None => 0.0,
        }
    }

    fn signin_code_input_rect(&self) -> Option<Rect> {
        let view = self.signin_view.as_ref()?;
        if !signin_input_step(&view.step) {
            return None;
        }
        let mut end = 190.0;
        if view.step == "need_captcha" && self.signin_captcha.is_some() {
            end = 172.0 + self.signin_captcha_height() + 16.0;
        }
        Some(signin_input_rect(end + 18.0))
    }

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

    fn has_usable_firefox_account(&self) -> bool {
        self.fx_accounts
            .iter()
            .any(|account| account.enabled && !account.needs_sign_in())
    }

    fn start_connect(&mut self) {
        if let Some(error) = self.startup_error.clone() {
            self.error_text = Some(error);
            return;
        }
        if self.fx_enabled() && self.fx_ready {
            // Firefox mode cannot connect without a signed-in Firefox Account.
            // Ask for sign-in straight away instead of starting the service
            // and waiting minutes for the core to report "no account".
            self.refresh_firefox_accounts();
            if !self.has_usable_firefox_account() {
                self.error_text = Some("Sign in to a Firefox account first.".into());
                self.begin_signin_page();
                self.signin_error = Some(
                    "Sign in to your Firefox account first, then come back and connect.".into(),
                );
                return;
            }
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
        self.uptime = 0;
        self.guard_until = Some(Instant::now() + Duration::from_millis(900));
        if let Err(err) = self.write_args() {
            self.error_text = Some(shorten(&err, 120));
            self.set_state(ConnState::Disconnected);
            return;
        }
        self.settings.save(&self.data_dir);
        if self.fx_enabled() {
            if self.fx_ready {
                self.push_firefox_settings();
            } else if let Some(err) = &self.fx_error {
                self.error_text = Some(shorten(err, 120));
                self.set_state(ConnState::Disconnected);
                return;
            }
        }
        if !bridge::start() {
            self.error_text = Some("Could not start the VPN service.".into());
            self.set_state(ConnState::Disconnected);
        }
    }

    fn request_disconnect(&mut self) {
        if self.state == ConnState::Connected || self.state == ConnState::Connecting {
            bridge::stop();
            self.set_state(ConnState::Disconnecting);
            self.stage = "Disconnecting…".into();
            self.open_menu = None;
        } else if self.state == ConnState::Disconnected {
            self.set_state(ConnState::Disconnected);
        }
    }

    fn toggle_connection(&mut self) {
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
            ConnState::Disconnected => self.start_connect(),
            ConnState::Connecting | ConnState::Connected => self.request_disconnect(),
            ConnState::Disconnecting => {}
        }
    }

    fn poll_status(&mut self) {
        let Some(st) = bridge::status() else {
            return;
        };
        self.handle_status(st);
    }

    fn handle_status(&mut self, st: Status) {
        const CONNECTED: i32 = 2;
        const CONNECTING: i32 = 1;
        const DISCONNECTING: i32 = 3;
        let now = Instant::now();
        self.uptime = st.uptime;
        match st.state {
            CONNECTED => {
                if self.state != ConnState::Connected {
                    self.set_state(ConnState::Connected);
                    self.connected_at = Some(now);
                }
                self.rates = (st.down_bps, st.up_bps);
                self.error_text = None;
                self.stage.clear();
            }
            CONNECTING => {
                if self.state == ConnState::Connecting || self.state == ConnState::Disconnected
                {
                    self.set_state(ConnState::Connecting);
                    if !st.stage.is_empty() {
                        self.stage = st.stage;
                    }
                }
            }
            DISCONNECTING => {
                self.set_state(ConnState::Disconnecting);
                self.stage = "Disconnecting…".into();
            }
            _ => {
                let guarded = self
                    .guard_until
                    .map(|until| now < until)
                    .unwrap_or(false);
                if self.state == ConnState::Connecting && guarded {
                    return;
                }
                let was = self.state;
                self.set_state(ConnState::Disconnected);
                self.rates = (0.0, 0.0);
                self.connected_at = None;
                self.uptime = 0;
                self.stage.clear();
                if was != ConnState::Disconnected {
                    if st.error == "__firefox_status__" {
                        self.error_text = Some(self.firefox_failure_text());
                    } else if !st.error.is_empty() {
                        self.error_text = Some(shorten(&st.error, 120));
                    } else {
                        self.error_text = None;
                    }
                }
            }
        }
    }

    fn pointer_over_popup(&self, pointer: Option<Pos2>) -> bool {
        match (self.open_menu, pointer) {
            (Some(kind), Some(pos)) => self.popup_rect(kind).contains(pos),
            _ => false,
        }
    }

    fn signin_append(&mut self, text: &str) {
        let clean: String = text.chars().filter(|ch| !ch.is_control()).collect();
        if clean.is_empty() {
            return;
        }
        match self.signin_focus {
            Some(SignInField::Email) => {
                if self.signin_email.chars().count() < 254 {
                    self.signin_email.push_str(&clean);
                }
            }
            Some(SignInField::Password) => {
                if self.signin_password.chars().count() < 254 {
                    self.signin_password.push_str(&clean);
                }
            }
            Some(SignInField::Code) => {
                if self.signin_code.chars().count() < 64 {
                    self.signin_code.push_str(&clean);
                }
            }
            None => {}
        }
    }

    fn signin_backspace(&mut self) {
        match self.signin_focus {
            Some(SignInField::Email) => {
                self.signin_email.pop();
            }
            Some(SignInField::Password) => {
                self.signin_password.pop();
            }
            Some(SignInField::Code) => {
                self.signin_code.pop();
            }
            None => {}
        }
    }

    /// Handles soft/hardware keyboard input for the in-app sign-in fields.
    fn handle_signin_keys(&mut self, ctx: &egui::Context) {
        if !self.signin_open || self.signin_busy {
            return;
        }
        let step = self.signin_view.as_ref().map(|view| view.step.clone());
        let editing = step.is_none()
            || step
                .as_deref()
                .map(signin_input_step)
                .unwrap_or(false);
        if !editing {
            return;
        }
        if step.is_none() && !matches!(self.signin_focus, Some(SignInField::Email) | Some(SignInField::Password)) {
            self.signin_focus = Some(SignInField::Email);
        } else if step.is_some() {
            self.signin_focus = Some(SignInField::Code);
        }
        let (events, enter) = ctx.input(|input| (input.events.clone(), input.key_pressed(egui::Key::Enter)));
        for event in events {
            match event {
                egui::Event::Text(text) => self.signin_append(&text),
                egui::Event::Key {
                    key: egui::Key::Backspace,
                    pressed: true,
                    ..
                } => self.signin_backspace(),
                egui::Event::Key {
                    key: egui::Key::Tab,
                    pressed: true,
                    ..
                } => {
                    if step.is_none() {
                        self.signin_focus = if self.signin_focus == Some(SignInField::Email) {
                            Some(SignInField::Password)
                        } else {
                            Some(SignInField::Email)
                        };
                    }
                }
                _ => {}
            }
        }
        if enter
            && (step.is_none()
                || step
                    .as_deref()
                    .map(|value| value.starts_with("need_"))
                    .unwrap_or(false))
        {
            // Enter in the e-mail field moves to the password field instead of
            // submitting a half-filled form; Enter in the password / code field
            // submits.
            if step.is_none() && self.signin_focus == Some(SignInField::Email) {
                self.signin_focus = Some(SignInField::Password);
                bridge::keyboard(true);
            } else {
                self.submit_signin(ctx);
            }
        }
    }

    fn handle_signin_click(&mut self, ctx: &egui::Context, pos: Pos2) {
        if signin_back_rect().contains(pos) {
            self.cancel_signin(ctx);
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
                if !self.signin_busy {
                    if step.is_none() {
                        if signin_input_rect(178.0).contains(pos) {
                            self.signin_focus = Some(SignInField::Email);
                            bridge::keyboard(true);
                            ctx.request_repaint();
                        } else if signin_input_rect(244.0).contains(pos) {
                            self.signin_focus = Some(SignInField::Password);
                            bridge::keyboard(true);
                            ctx.request_repaint();
                        }
                    } else if let Some(box_rect) = self.signin_code_input_rect() {
                        if box_rect.contains(pos) {
                            self.signin_focus = Some(SignInField::Code);
                            bridge::keyboard(true);
                            ctx.request_repaint();
                        }
                    }
                }
                if self.signin_primary_rect().contains(pos) {
                    self.submit_signin(ctx);
                } else if self.signin_secondary_rect().contains(pos) {
                    self.cancel_signin(ctx);
                }
            }
        }
    }

    fn handle_pointer_click(&mut self, ctx: &egui::Context, pos: Pos2) {
        if let Some(kind) = self.open_menu {
            let popup = self.popup_rect(kind);
            let labels_len = self.menu_labels(kind).len();
            let visible = labels_len.min(POPUP_MAX_VISIBLE);
            let max_scroll = labels_len.saturating_sub(visible);
            let scroll = self.popup_scroll.min(max_scroll);
            let mut chosen = None;
            for display in 0..visible {
                if popup_item_rect(popup, display).contains(pos) {
                    chosen = Some(scroll + display);
                    break;
                }
            }
            if let Some(index) = chosen {
                self.apply_menu_choice(ctx, kind, index);
            }
            self.open_menu = None;
            return;
        }

        if self.state != ConnState::Disconnecting && self.layout.power_rect().contains(pos) {
            self.toggle_connection();
            return;
        }

        if self.layout.github_rect().contains(pos) {
            open_url("https://github.com/cptmehdi/aethertunnel");
            return;
        }

        for (index, mode) in Appearance::ALL.iter().enumerate() {
            if self.layout.appearance_seg_rect(index).contains(pos) {
                self.set_appearance(ctx, *mode);
                return;
            }
        }

        if self.options_locked() {
            return;
        }

        for row in 0..APPEARANCE_ROW {
            if self.layout.row_rect(row).contains(pos) {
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

    fn handle_popup_pointer(&mut self, ctx: &egui::Context, pointer: Option<Pos2>) {
        let Some(kind) = self.open_menu else {
            self.popup_drag_y = None;
            self.popup_drag_start_y = None;
            self.popup_drag_acc = 0.0;
            self.popup_drag_moved = false;
            return;
        };
        let labels_len = self.menu_labels(kind).len();
        let visible = labels_len.min(POPUP_MAX_VISIBLE);
        let max_scroll = labels_len.saturating_sub(visible);
        self.popup_scroll = self.popup_scroll.min(max_scroll);
        if max_scroll == 0 {
            self.popup_drag_y = None;
            self.popup_drag_start_y = None;
            self.popup_drag_acc = 0.0;
            return;
        }
        let popup = self.popup_rect(kind);
        let down = ctx.input(|input| input.pointer.primary_down());
        let scroll_y = ctx.input(|input| input.smooth_scroll_delta.y);
        let Some(pos) = pointer else {
            if !down {
                self.popup_drag_y = None;
                self.popup_drag_start_y = None;
                self.popup_drag_acc = 0.0;
            }
            return;
        };
        let over = popup.contains(pos);
        if over && scroll_y.abs() > 0.5 {
            let steps = ((scroll_y.abs() / (POPUP_ITEM_H * 0.6)).ceil() as usize).max(1);
            if scroll_y < 0.0 {
                self.popup_scroll = (self.popup_scroll + steps).min(max_scroll);
            } else {
                self.popup_scroll = self.popup_scroll.saturating_sub(steps);
            }
            ctx.request_repaint();
        }
        if down && over {
            if self.popup_drag_start_y.is_none() {
                self.popup_drag_start_y = Some(pos.y);
                self.popup_drag_y = Some(pos.y);
                self.popup_drag_acc = 0.0;
                self.popup_drag_moved = false;
            }
            if let Some(last) = self.popup_drag_y {
                let dy = pos.y - last;
                self.popup_drag_acc += dy;
                let step = POPUP_ITEM_H * 0.7;
                while self.popup_drag_acc <= -step && self.popup_scroll < max_scroll {
                    self.popup_scroll += 1;
                    self.popup_drag_acc += step;
                    self.popup_drag_moved = true;
                }
                while self.popup_drag_acc >= step && self.popup_scroll > 0 {
                    self.popup_scroll -= 1;
                    self.popup_drag_acc -= step;
                    self.popup_drag_moved = true;
                }
                if let Some(start) = self.popup_drag_start_y {
                    if (pos.y - start).abs() > 7.0 {
                        self.popup_drag_moved = true;
                    }
                }
            }
            self.popup_drag_y = Some(pos.y);
        } else if !down {
            self.popup_drag_y = None;
            self.popup_drag_start_y = None;
            self.popup_drag_acc = 0.0;
        }
    }

    fn draw_page(&mut self, ctx: &egui::Context, intro: &IntroVisual) {
        // Draw with the scale and screen rectangle that are active for this
        // pass. The size comes straight from egui, so a split-screen divider
        // or a freeform window edge is followed on every frame.
        let active_ppp = ctx.pixels_per_point().max(0.05);
        let live = ctx.screen_rect();
        let screen = if live.width() > 1.0 && live.height() > 1.0 {
            live
        } else if self.screen_px[0] > 100.0 && self.screen_px[1] > 100.0 {
            Rect::from_min_size(
                Pos2::new(0.0, 0.0),
                Vec2::new(
                    self.screen_px[0] / active_ppp,
                    self.screen_px[1] / active_ppp,
                ),
            )
        } else {
            live
        };
        let w_px = screen.width() * active_ppp;
        let h_px = screen.height() * active_ppp;
        // Pick the design scale for the new window size. It becomes active
        // on the next pass, so this pass keeps its own consistent scale.
        let ppp = design_ppp(w_px, h_px, self.insets);
        if (ppp - active_ppp).abs() > active_ppp * 0.02 {
            ctx.set_pixels_per_point(ppp);
            ctx.request_repaint();
        }

        // Safe area (notch and system bars) for this pass, in points.
        let inset_l = self.insets[0] / active_ppp;
        let inset_t = self.insets[1] / active_ppp;
        let inset_r = self.insets[2] / active_ppp;
        let inset_b = self.insets[3] / active_ppp;
        let safe = Rect::from_min_size(
            Pos2::new(screen.min.x + inset_l, screen.min.y + inset_t),
            Vec2::new(
                (screen.width() - inset_l - inset_r).max(1.0),
                (screen.height() - inset_t - inset_b).max(1.0),
            ),
        );

        let c = theme::palette_for(self.effective_dark, self.fx_enabled());
        // Background fills the whole window, including the notch area and
        // the transparent system bars.
        ctx.layer_painter(LayerId::background())
            .rect_filled(screen, 0.0, c.window);

        // While the opening cover is fully opaque, skip painting the page so
        // low-end devices only animate the light intro mark. The page is
        // painted once behind the cover (intro.warm_page) to warm up the font
        // atlas and textures before the reveal.
        let warm_now = intro.warm_page && !self.page_warmed;
        if intro.overlay >= 0.999 && !warm_now {
            self.draw_intro(ctx, &c, screen, intro, active_ppp);
            return;
        }

        // The sign-in page is a fixed 390x568 design box scaled to fit the
        // safe area (system bars only - the keyboard is never part of the
        // layout, so opening it never rescales or re-centres the page).
        // When the keyboard would cover the main button on shorter screens,
        // the page pans up smoothly by the minimum amount needed.
        if self.signin_open {
            self.handle_signin_keys(ctx);
            const SIGNIN_W: f32 = 390.0;
            const SIGNIN_H: f32 = 568.0;
            let s = (safe.width() / SIGNIN_W)
                .min(safe.height() / SIGNIN_H)
                .clamp(0.05, 4.0);
            let mut origin = Vec2::new(
                safe.center().x - SIGNIN_W * s * 0.5,
                safe.center().y - SIGNIN_H * s * 0.5,
            );
            let kb_h = self.ime_px / active_ppp;
            let target_lift = if kb_h > 1.0 {
                let kb_top = screen.max.y - kb_h;
                // Keep the main action (Continue / Sign in / Try again) and
                // the focused field above the keyboard, with an 8pt margin.
                let field_bottom = match self.signin_focus {
                    Some(SignInField::Email) => 214.0,
                    Some(SignInField::Password) => 280.0,
                    _ => 0.0,
                };
                let action_bottom = self.signin_primary_rect().max.y.max(field_bottom);
                let needed = (origin.y + (action_bottom + 8.0) * s - kb_top).max(0.0);
                // Keep the form heading ("Firefox account") below the status
                // bar; the decorative top bar may scroll away on short screens.
                let max_lift = (origin.y + 88.0 * s - safe.min.y).max(0.0);
                needed.min(max_lift)
            } else {
                0.0
            };
            let lift = ctx.animate_value_with_time(Id::new("signin-kb-lift"), target_lift, 0.14);
            origin.y -= lift;
            let signin_layer = LayerId::new(Order::Middle, Id::new("aether-signin"));
            ctx.set_transform_layer(signin_layer, egui::emath::TSTransform::new(origin, s));
            let pointer = ctx.pointer_interact_pos().map(|p| {
                Pos2::new((p.x - origin.x) / s, (p.y - origin.y) / s)
            });
            if intro.interactive && ctx.input(|input| input.pointer.primary_clicked()) {
                if let Some(pos) = pointer {
                    self.handle_signin_click(ctx, pos);
                }
            }
            let painter = ctx.layer_painter(signin_layer);
            self.draw_signin_page(&painter, &c, pointer, ctx);
            self.page_warmed = true;
            self.draw_intro(ctx, &c, screen, intro, active_ppp);
            return;
        }

        // The layout fills the safe area. If the safe area is smaller than
        // the smallest comfortable canvas (only possible for a moment while
        // a resize is catching up), the whole page is scaled down to fit.
        let (min_w, min_h) = if is_landscape(safe.width(), safe.height()) {
            (COLS_MIN_W, COLS_MIN_H)
        } else {
            (STACK_MIN_W, STACK_MIN_H)
        };
        let fit = (safe.width() / min_w)
            .min(safe.height() / min_h)
            .min(1.0)
            .max(0.02);
        let canvas = Rect::from_min_size(
            Pos2::new(0.0, 0.0),
            Vec2::new(safe.width() / fit, safe.height() / fit),
        );
        self.layout = Layout::for_safe(canvas);
        let origin = Vec2::new(safe.min.x, safe.min.y + intro.slide);

        let page_layer = LayerId::new(Order::Middle, Id::new("aether-page"));
        ctx.set_transform_layer(
            page_layer,
            egui::emath::TSTransform::new(origin, fit),
        );

        let pointer = ctx.pointer_interact_pos().map(|p| {
            Pos2::new((p.x - origin.x) / fit, (p.y - origin.y) / fit)
        });
        if intro.interactive {
            self.handle_popup_pointer(ctx, pointer);
        }
        if intro.interactive && ctx.input(|input| input.pointer.primary_clicked()) {
            if let Some(pos) = pointer {
                if !(self.open_menu.is_some() && self.popup_drag_moved) {
                    self.handle_pointer_click(ctx, pos);
                }
            }
            self.popup_drag_moved = false;
        } else if !ctx.input(|input| input.pointer.primary_down()) {
            self.popup_drag_moved = false;
        }

        let painter = ctx.layer_painter(page_layer);
        let page_pointer = if !intro.interactive || self.pointer_over_popup(pointer) {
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
        self.page_warmed = true;
        self.draw_intro(ctx, &c, screen, intro, active_ppp);
    }

    /// Opening animation layer drawn above the page: an opaque window-coloured
    /// cover that dissolves away while the page slides up, plus the badge
    /// that hands over from the Android launch cover.
    fn draw_intro(
        &self,
        ctx: &egui::Context,
        c: &Palette,
        screen: Rect,
        intro: &IntroVisual,
        ppp: f32,
    ) {
        if intro.overlay <= 0.002 && intro.logo.is_none() {
            return;
        }
        let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("aether-intro")));
        if intro.overlay > 0.002 {
            let alpha = (intro.overlay * 255.0).round().clamp(0.0, 255.0) as u8;
            painter.rect_filled(screen, 0.0, theme::with_alpha(c.window, alpha));
        }
        let Some(logo) = &intro.logo else {
            return;
        };
        let alpha = logo.alpha.clamp(0.0, 1.0);
        if alpha <= 0.004 {
            return;
        }
        let center = screen.center();
        let dp = if self.density > 0.05 && ppp > 0.05 {
            self.density / ppp
        } else {
            1.0
        };
        let base_r = self.badge_circle_dp * 0.5 * dp;
        let r = base_r * logo.scale;
        // Clean badge fade/scale only: no extra glow or ripple shapes, which
        // keeps the entrance perfectly smooth on low-end GPUs.
        // Dark circular badge, same proportion as the Android 12 splash icon.
        let circle_alpha = (255.0 * alpha).round().clamp(0.0, 255.0) as u8;
        painter.circle_filled(
            center,
            r,
            theme::with_alpha(Color32::from_rgb(0x1A, 0x1E, 0x30), circle_alpha),
        );
        if self.badge_ring {
            painter.circle_stroke(
                center,
                r - 0.6,
                Stroke::new(
                    1.0_f32,
                    Color32::from_rgba_unmultiplied(225, 231, 255, (46.0 * alpha) as u8),
                ),
            );
        }
        // The "A" mark from the launcher foreground (clipped to the disc on
        // Android 12+ to match the system splash rendering).
        let glyph_side = self.badge_glyph_dp * dp * logo.scale;
        painter.image(
            self.splash_mark.id(),
            Rect::from_center_size(center, Vec2::splat(glyph_side)),
            Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
            Color32::from_white_alpha(circle_alpha),
        );
    }

    fn draw_header(
        &self,
        painter: &Painter,
        c: &Palette,
        pointer: Option<Pos2>,
        ctx: &egui::Context,
    ) {
        let top = self.layout.header_y;
        let left = self.layout.left;
        let logo_rect = rect(left, top, left + 30.0, top + 30.0);
        painter.image(
            self.logo.id(),
            logo_rect,
            Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        let title_font = theme::medium(13.0);
        theme::paint_tracked(
            painter,
            Pos2::new(left + 38.0, top + 9.0),
            Align2::LEFT_CENTER,
            "AETHER",
            title_font.clone(),
            c.text,
            2.6,
        );
        let title_w = theme::tracked_width(painter, "AETHER", title_font, 2.6);
        let badge_text = format!("v{}", env!("CARGO_PKG_VERSION"));
        let badge_font = theme::medium(7.6);
        let badge_w = theme::text_width(painter, &badge_text, badge_font.clone()) + 10.0;
        let badge_h = 14.0;
        let badge_x = left + 38.0 + title_w + 7.0;
        let badge_rect = rect(
            badge_x,
            top + 9.0 - badge_h * 0.5,
            badge_x + badge_w,
            top + 9.0 + badge_h * 0.5,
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
            Pos2::new(left + 38.0, top + 24.0),
            Align2::LEFT_CENTER,
            if firefox { "FIREFOX VPN" } else { "PRIVATE TUNNEL" },
            theme::regular(7.0),
            if firefox { c.accent } else { c.muted },
            1.3,
        );

        let github_rect = self.layout.github_rect();
        let github_hovered = hover_at(pointer, github_rect);
        let g = ctx.animate_bool_with_time(Id::new("header-github"), github_hovered, 0.10);
        if g > 0.01 {
            painter.rect(github_rect, 9.0, theme::with_alpha(c.card_hi, (235.0 * g) as u8), Stroke::NONE);
        }
        let gc = if github_hovered { c.text } else { c.muted };
        draw_github_icon(painter, self.github.id(), github_rect.center(), 18.0, gc);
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
        const RING_W: f32 = 3.8;
        const ARC_SWEEP: f32 = 360.0;
        const WAVE_AMP: f32 = 3.0;
        const WAVE_FREQ: f32 = 5.0;

        let hero = self.layout.hero;
        painter.rect(
            hero,
            26.0,
            c.hero,
            Stroke::new(1.0_f32, c.hero_border),
        );

        let has_error = self.state == ConnState::Disconnected && self.error_text.is_some();
        let firefox = self.fx_enabled();
        let fx_colors = foxart::palette(c.dark);
        let accent = c.accent;
        let (status, dot_color, status_color) = match self.state {
            ConnState::Disconnected => {
                if has_error {
                    ("CONNECTION FAILED", c.danger, c.danger)
                } else {
                    ("READY TO CONNECT", c.accent, c.hero_muted)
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
        let status_y = self.layout.status_y;
        let compact = hero.width() < 330.0;
        let status_font = if compact {
            theme::medium(7.2)
        } else {
            theme::medium(8.6)
        };
        let status_track = if compact { 0.8 } else { 1.6 };
        let dot_center = Pos2::new(hero.min.x + 23.0, status_y);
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
            Pos2::new(hero.min.x + 33.0, status_y),
            Align2::LEFT_CENTER,
            status,
            status_font,
            status_color,
            status_track,
        );

        let chip_text = if firefox {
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
        let chip_font = theme::medium(if compact { 6.8 } else { 7.2 });
        let chip_track = if compact { 0.6 } else { 1.0 };
        let chip_pad = if compact { 12.0 } else { 18.0 };
        let chip_width = theme::tracked_width(painter, &chip_text, chip_font.clone(), chip_track)
            + chip_pad;
        let chip_x1 = hero.max.x - 16.0;
        let chip = rect(chip_x1 - chip_width, status_y - 10.0, chip_x1, status_y + 10.0);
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
            Pos2::new(chip.max.x - chip_pad * 0.5, status_y),
            Align2::RIGHT_CENTER,
            &chip_text,
            chip_font,
            chip_text_color,
            chip_track,
        );

        let center = self.layout.power_center;
        let ring_r = self.layout.ring_r;
        let ring_k = ring_r / RING_BASE_R;
        let power_enabled = self.state != ConnState::Disconnecting;
        let power_hover = power_enabled && hover_at(pointer, self.layout.power_rect());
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
            let radius = ring_r + 3.0 * ring_k + 25.0 * ring_k * eased;
            let alpha = ((1.0 - t) * (1.0 - t) * 170.0) as u8;
            painter.circle_stroke(
                center,
                radius,
                Stroke::new(
                    (2.2_f32 * (1.0 - t) + 0.6) * ring_k.clamp(0.8, 1.2),
                    theme::with_alpha(arc_color, alpha),
                ),
            );
        }

        let ring_w = RING_W * ring_k.clamp(0.82, 1.25);
        let since_state = self.state_since.elapsed().as_secs_f32();
        match self.state {
            ConnState::Disconnected => {
                let grow = ease_out_cubic(since_state / 0.42);
                paint_ring_arc(
                    painter,
                    center,
                    ring_r,
                    -90.0,
                    ARC_SWEEP * grow,
                    ring_w,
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
                    foxart::paint_ground(painter, center, ring_r, ring_w, time, &fx_colors);
                } else {
                    let (morph_speed, wave_speed, min_amp) =
                        if self.state == ConnState::Connecting {
                            (0.55_f64, 10.5_f64, 0.62_f32)
                        } else {
                            (0.45, 8.0, 0.50)
                        };
                    // Breathe the wave depth but never flatten the ring: it must
                    // keep moving the whole time until the connection is ready.
                    let m =
                        (0.5 - 0.5 * (time * morph_speed * std::f64::consts::TAU).cos()) as f32;
                    let smooth = m * m * (3.0 - 2.0 * m);
                    let amp =
                        WAVE_AMP * ring_k.clamp(0.8, 1.3) * (min_amp + (1.0 - min_amp) * smooth);
                    // The wave travels around the ring without a pause or reset.
                    let phase = -(time * wave_speed) as f32;
                    paint_ring_arc(
                        painter,
                        center,
                        ring_r,
                        -90.0,
                        ARC_SWEEP,
                        ring_w,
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
                    ring_r,
                    -90.0,
                    ARC_SWEEP * grow,
                    ring_w,
                    arc_color,
                    0.0,
                    WAVE_FREQ,
                    0.0,
                );
            }
        }

        let inner_radius = 33.0 * ring_k * (1.0 + 0.07 * press + 0.025 * power_t);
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
            Pos2::new(center.x, center.y + 1.5 * ring_k),
            11.0 * ring_k * glyph_scale,
            -55.0,
            290.0,
            2.2_f32 * ring_k,
            glyph_color,
            0.0,
            1.0,
            0.0,
        );
        let glyph_top = center.y + 1.5 * ring_k - 13.0 * ring_k * glyph_scale;
        let glyph_bottom = center.y + 1.5 * ring_k - 2.0 * ring_k * glyph_scale;
        painter.line_segment(
            [
                Pos2::new(center.x, glyph_top),
                Pos2::new(center.x, glyph_bottom),
            ],
            Stroke::new(2.2_f32 * ring_k, glyph_color),
        );
        if power_hover {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }

        if firefox && self.state == ConnState::Connecting {
            // The fox keeps a static spot at the top of the ring; the ground
            // spinning beneath it makes it look like it is running the lap.
            let ground = Pos2::new(center.x, center.y - ring_r);
            foxart::paint_fox(painter, ground, ring_r, time, &fx_colors);
        }

        let hint_y = self.layout.hint_y;
        let hero_cx = hero.center().x;
        let wrap_w = (hero.width() - 56.0).max(80.0);
        match self.state {
            ConnState::Disconnected => {
                if let Some(error) = &self.error_text {
                    theme::paint_wrapped_centered(
                        painter,
                        hero_cx,
                        hint_y,
                        &shorten(error, 112),
                        theme::regular(9.2),
                        c.danger,
                        wrap_w,
                    );
                } else {
                    painter.text(
                        Pos2::new(hero_cx, hint_y),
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
                    Pos2::new(hero_cx, hint_y),
                    Align2::CENTER_CENTER,
                    hint,
                    theme::regular(9.6),
                    c.hero_muted,
                );
            }
            ConnState::Connected => {
                let secs = if self.uptime > 0 {
                    self.uptime
                } else {
                    self.connected_at
                        .map(|started| started.elapsed().as_secs())
                        .unwrap_or(0)
                };
                let hint = format!("Tunnel active · {}", format_uptime(secs));
                painter.text(
                    Pos2::new(hero_cx, hint_y),
                    Align2::CENTER_CENTER,
                    hint,
                    theme::regular(9.6),
                    c.hero_muted,
                );
            }
            ConnState::Disconnecting => {
                painter.text(
                    Pos2::new(hero_cx, hint_y),
                    Align2::CENTER_CENTER,
                    "Closing the tunnel…",
                    theme::regular(9.6),
                    c.hero_muted,
                );
            }
        }

        let value_y = self.layout.value_y;
        let label_y = self.layout.label_y;
        let rate_offset = hero.width() * 0.227;
        let down_x = hero_cx - rate_offset;
        let up_x = hero_cx + rate_offset;
        paint_rate(
            painter,
            down_x,
            value_y,
            self.rates.0,
            c.chart_down,
            c.hero_muted,
        );
        paint_rate(
            painter,
            up_x,
            value_y,
            self.rates.1,
            c.chart_up,
            c.hero_muted,
        );
        theme::paint_tracked(
            painter,
            Pos2::new(down_x, label_y),
            Align2::CENTER_CENTER,
            "DOWNLOAD",
            theme::medium(7.6),
            c.hero_muted,
            1.5,
        );
        theme::paint_tracked(
            painter,
            Pos2::new(up_x, label_y),
            Align2::CENTER_CENTER,
            "UPLOAD",
            theme::medium(7.6),
            c.hero_muted,
            1.5,
        );
        painter.line_segment(
            [
                Pos2::new(hero_cx, value_y - 14.0),
                Pos2::new(hero_cx, label_y + 9.0),
            ],
            Stroke::new(1.0_f32, theme::with_alpha(c.hero_border, 160)),
        );
    }

    fn draw_signin_page(
        &mut self,
        painter: &Painter,
        c: &Palette,
        pointer: Option<Pos2>,
        ctx: &egui::Context,
    ) {
        // Top bar: back arrow and the page title.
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

        painter.rect(
            signin_card_rect(),
            24.0,
            c.card,
            Stroke::new(1.0_f32, c.border),
        );

        let step = self.signin_view.as_ref().map(|view| view.step.clone());
        match step.as_deref() {
            None => self.draw_signin_start(painter, c, pointer, ctx),
            Some("done") => self.draw_signin_done(painter, c, pointer, ctx),
            Some("failed") | Some("cancelled") => {
                self.draw_signin_failed(painter, c, pointer, ctx)
            }
            Some("working") => self.draw_signin_working(painter, c, pointer, ctx),
            Some(_) => self.draw_signin_step(painter, c, pointer, ctx),
        }
    }

    fn draw_signin_start(
        &mut self,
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
        let busy = self.signin_busy;
        let email_box = signin_input_rect(178.0);
        paint_signin_field(
            painter,
            c,
            email_box,
            &self.signin_email,
            "name@example.com",
            !busy && self.signin_focus == Some(SignInField::Email),
            false,
            ctx,
            Id::new("signin-email"),
        );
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
        paint_signin_field(
            painter,
            c,
            pass_box,
            &self.signin_password,
            "Password",
            !busy && self.signin_focus == Some(SignInField::Password),
            true,
            ctx,
            Id::new("signin-password"),
        );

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
            email_box.min.x + 8.0,
            email_box.min.y,
            email_box.max.x - 8.0,
            email_box.max.y,
        );
        let pass_edit = rect(
            pass_box.min.x + 8.0,
            pass_box.min.y,
            pass_box.max.x - 8.0,
            pass_box.max.y,
        );
        if pointer.map(|pos| email_edit.contains(pos)).unwrap_or(false)
            || pointer.map(|pos| pass_edit.contains(pos)).unwrap_or(false)
        {
            ctx.set_cursor_icon(CursorIcon::Text);
        }
    }

    fn draw_signin_step(
        &mut self,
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

        let busy = self.signin_busy;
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
            let box_rect = self
                .signin_code_input_rect()
                .unwrap_or_else(|| signin_input_rect(end + 18.0));
            let hint = if view.step == "need_captcha" {
                "Characters in the image"
            } else {
                "Code"
            };
            paint_signin_field(
                painter,
                c,
                box_rect,
                &self.signin_code,
                hint,
                !busy && self.signin_focus == Some(SignInField::Code),
                false,
                ctx,
                Id::new("signin-code"),
            );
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
    fn draw_options(
        &self,
        painter: &Painter,
        c: &Palette,
        pointer: Option<Pos2>,
        ctx: &egui::Context,
    ) {
        painter.rect(
            self.layout.options,
            24.0,
            c.card,
            Stroke::new(1.0_f32, c.border),
        );
        theme::paint_tracked(
            painter,
            Pos2::new(self.layout.options.min.x + 16.0, self.layout.title_y),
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
                Pos2::new(self.layout.options.max.x - 16.0, self.layout.title_y),
                Align2::RIGHT_CENTER,
                "LOCKED",
                theme::medium(7.2),
                c.faint,
                1.3,
            );
        }

        let accent = c.toggle_on;
        let labels: [&str; ROW_COUNT] = if self.fx_enabled() {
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
            let row = self.layout.row_rect(index);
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
                Pos2::new(row.min.x + 8.0, cy),
                Align2::LEFT_CENTER,
                *label,
                theme::regular(10.6),
                label_color,
            );

            if is_appearance {
                let control = self.layout.appearance_control_rect();
                painter.rect(control, 8.0, c.card_hi, Stroke::NONE);
                for (seg_index, mode) in Appearance::ALL.iter().enumerate() {
                    let seg = self.layout.appearance_seg_rect(seg_index);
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
                    Pos2::new(row.max.x - 20.0, cy),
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
                draw_chevron(
                    painter,
                    Pos2::new(row.max.x - 11.5, cy),
                    open,
                    chevron_color,
                );
                if hovered {
                    ctx.set_cursor_icon(CursorIcon::PointingHand);
                }
            } else if self.fx_enabled() {
                // Firefox account: opens the in-app sign-in page.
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
                    Pos2::new(row.max.x - 20.0, cy),
                    Align2::RIGHT_CENTER,
                    text,
                    theme::regular(10.2),
                    value_color,
                );
                draw_chevron_right(
                    painter,
                    Pos2::new(row.max.x - 11.5, cy),
                    if locked { c.faint } else { c.muted },
                );
                if hovered {
                    ctx.set_cursor_icon(CursorIcon::PointingHand);
                }
            } else {
                draw_toggle(
                    painter,
                    c,
                    self.layout.toggle_rect(index),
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
        for display in 0..visible {
            let index = scroll + display;
            let item = popup_item_rect(popup, display);
            let selected = index == current;
            let hovered = hover_at(pointer, item);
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

        // A thin scrollbar when the server list is longer than the popup.
        if max_scroll > 0 {
            let track = rect(
                popup.max.x - 6.5,
                popup.min.y + 7.0,
                popup.max.x - 3.5,
                popup.max.y - 7.0,
            );
            painter.rect_filled(track, 1.5, theme::with_alpha(c.border, 170));
            let thumb_h = (track.height() * visible as f32 / labels.len() as f32).max(20.0);
            let travel = (track.height() - thumb_h).max(0.0);
            let t = scroll as f32 / max_scroll as f32;
            let y0 = track.min.y + travel * t;
            painter.rect_filled(rect(track.min.x, y0, track.max.x, y0 + thumb_h), 1.5, accent);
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
    let (number, unit) = rate_parts(bytes_per_sec);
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

impl eframe::App for App {    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();

        let frames_before = self.frames_drawn;
        if frames_before >= 2 && !self.first_presented {
            // Two frames (same background and badge) have been presented:
            // the launch cover can hand over without a blink.
            self.first_presented = true;
            bridge::notify_first_frame();
        }
        let splash_active = if self.intro.waiting_for_splash() {
            bridge::splash_active()
        } else {
            false
        };
        self.intro.advance(now, frames_before >= 2, splash_active);
        let intro = self.intro.visual();

        let back = bridge::take_back_requested()
            || ctx.input(|input| {
                input.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::Key {
                            key: egui::Key::Escape,
                            pressed: true,
                            repeat: false,
                            ..
                        }
                    )
                })
            });
        if back {
            if self.signin_open {
                self.cancel_signin(ctx);
            } else if self.open_menu.is_some() {
                self.open_menu = None;
                self.popup_drag_y = None;
                self.popup_drag_start_y = None;
                self.popup_drag_acc = 0.0;
                self.popup_drag_moved = false;
            } else {
                bridge::move_to_back();
            }
        }
        bridge::set_back_consumable(self.signin_open || self.open_menu.is_some());

        let fx_events: Vec<FxEvent> = self.fx_events_rx.try_iter().collect();
        for event in fx_events {
            self.handle_fx_event(event, ctx);
        }
        if intro.interactive {
            self.ensure_firefox_core(ctx);
        }

        let poll_every = match self.state {
            ConnState::Connecting | ConnState::Disconnecting => Duration::from_millis(120),
            ConnState::Connected => Duration::from_millis(400),
            ConnState::Disconnected => Duration::from_millis(800),
        };
        if now.duration_since(self.last_status_poll) >= poll_every {
            self.last_status_poll = now;
            self.poll_status();
        }

        if now.duration_since(self.last_insets_poll) >= Duration::from_millis(150) {
            self.last_insets_poll = now;
            let (l, t, r, b, w, h, _density, ime_px) = bridge::insets();
            if (l - self.insets[0]).abs() + (t - self.insets[1]).abs()
                + (r - self.insets[2]).abs()
                + (b - self.insets[3]).abs()
                > 0.5
            {
                self.insets = [l, t, r, b];
            }
            if (ime_px - self.ime_px).abs() > 0.5 {
                self.ime_px = ime_px;
            }
            if w > 0.0 && h > 0.0 && (w != self.screen_px[0] || h != self.screen_px[1]) {
                self.screen_px = [w, h];
            }
            if self.insets == [0.0; 4]
                && now.duration_since(self.created_at) > Duration::from_millis(1500)
                && now.duration_since(self.last_prepare) > Duration::from_millis(3000)
            {
                self.last_prepare = now;
                bridge::prepare();
            }
        }

        if self.settings.appearance == Appearance::System
            && now.duration_since(self.last_theme_check) >= Duration::from_millis(1000)
        {
            self.last_theme_check = now;
            let dark = bridge::is_system_dark();
            if dark != self.system_dark {
                self.system_dark = dark;
                self.sync_theme(ctx);
            }
        }

        self.ripples
            .retain(|ripple| ripple.start.elapsed() < Duration::from_millis(760));

        self.draw_page(ctx, &intro);
        self.frames_drawn = self.frames_drawn.saturating_add(1);

        let pulsing = self
            .pulse_at
            .map(|at| at.elapsed() < Duration::from_millis(360))
            .unwrap_or(false);
        let growing = self.state_since.elapsed() < Duration::from_millis(700);
        if !self.intro.done {
            // Repaint immediately so the next frame lands on the next vsync
            // instead of on a separate 16 ms timer (no uneven pacing).
            ctx.request_repaint();
        } else if pulsing
            || growing
            || !self.ripples.is_empty()
            || matches!(
                self.state,
                ConnState::Connecting | ConnState::Disconnecting
            )
        {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else if self.state == ConnState::Connected {
            ctx.request_repaint_after(Duration::from_millis(400));
        } else if self.signin_open {
            ctx.request_repaint_after(Duration::from_millis(120));
        } else if self.open_menu.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if self.fx_enabled() && (!self.fx_ready || !self.fx_locations_done) {
            ctx.request_repaint_after(Duration::from_millis(200));
        } else {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }
}
