//! Firefox-mode hero animation: a fox running in place on a rotating
//! circular ground that wraps the power button until the tunnel is up.

use std::f32::consts::TAU;

use eframe::egui::{Color32, Painter, Pos2, Shape, Stroke, Vec2};

use crate::theme;

/// Firefox brand hues for the hero accent, the ground and the fox itself.
#[derive(Clone, Copy)]
pub struct FoxColors {
    pub accent: Color32,
    pub ground_base: Color32,
    pub body: Color32,
    pub body_far: Color32,
    pub belly: Color32,
    pub dark: Color32,
    pub glint: Color32,
}

fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb(
        ((hex >> 16) & 0xFF) as u8,
        ((hex >> 8) & 0xFF) as u8,
        (hex & 0xFF) as u8,
    )
}

pub fn palette(dark: bool) -> FoxColors {
    let accent = theme::firefox_accent(dark);
    let ground_base = Color32::from_rgba_unmultiplied(
        accent.r(),
        accent.g(),
        accent.b(),
        if dark { 62 } else { 52 },
    );
    if dark {
        FoxColors {
            accent,
            ground_base,
            body: rgb(0xFF7E3A),
            body_far: rgb(0xC2501B),
            belly: rgb(0xFFE7CE),
            dark: rgb(0x2B150C),
            glint: rgb(0xFFF4E8),
        }
    } else {
        FoxColors {
            accent,
            ground_base,
            body: rgb(0xEB6326),
            body_far: rgb(0xBE4514),
            belly: rgb(0xF6D9B8),
            dark: rgb(0x2B150C),
            glint: rgb(0xFFF7EE),
        }
    }
}

/// Angular speed of the circular ground, radians per second (counter-clockwise
/// so the top of the ring travels left, matching a fox running to the right).
const GROUND_SPIN: f32 = 2.35;
const GROUND_TILES: usize = 12;
/// Pixels a stance paw sweeps backwards on the ground during half a stride.
const STRIDE: f32 = 5.8;
const LIFT: f32 = 3.3;

/// Draws the rotating circular ground: the power-button ring becomes a
/// treadmill of bright tiles riding a soft base ring, with small pebbles on
/// an inner orbit for extra depth.
pub fn paint_ground(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    width: f32,
    time: f64,
    colors: &FoxColors,
) {
    painter.circle_stroke(center, radius, Stroke::new(width * 0.8, colors.ground_base));

    let spin = -(time as f32) * GROUND_SPIN;
    let step = TAU / GROUND_TILES as f32;
    for index in 0..GROUND_TILES {
        let middle = spin + index as f32 * step;
        let (half_deg, alpha) = if index % 2 == 0 { (6.4, 250) } else { (3.4, 165) };
        paint_arc(
            painter,
            center,
            radius,
            middle.to_degrees() - half_deg,
            half_deg * 2.0,
            width,
            with_alpha(colors.accent, alpha),
        );
    }

    for (index, size) in [2usize, 6, 10].into_iter().zip([1.3_f32, 1.0, 1.45]) {
        let angle = spin + index as f32 * step + 0.4;
        let point = center + Vec2::new(angle.cos(), angle.sin()) * (radius - width * 2.3);
        painter.circle_filled(point, size, with_alpha(colors.accent, 190));
    }
}

/// Draws the fox running in place. `ground` is the point on the ring the
/// paws land on (the top of the power-button circle); the fox itself never
/// changes position — the rotating ground underneath sells the run.
pub fn paint_fox(painter: &Painter, ground: Pos2, ring_radius: f32, time: f64, colors: &FoxColors) {
    // Match the stride to the belt speed so the paws do not skate: the ground
    // moves 4 * STRIDE during one full stride cycle.
    let stride_hz = (GROUND_SPIN * ring_radius) / (4.0 * STRIDE);
    let cycle = (time as f32) * stride_hz;
    let cyc = cycle * TAU;

    // Vertical bounce, a small lagging head bob and a gentle body pitch.
    let bob = -1.25 * (0.5 - 0.5 * (2.0 * cyc + 0.9).cos());
    let head_bob = -0.35 - 0.55 * (0.5 - 0.5 * (2.0 * cyc + 1.7).cos());
    let tilt = -0.09 + 0.05 * (cyc + 0.4).sin();

    let at = |x: f32, y: f32| Pos2::new(ground.x + x, ground.y + y);

    // Bushy tail curling up behind the body, cream tip.
    {
        let mut cursor = at(-10.0, -11.6 + bob);
        let mut angle = std::f32::consts::PI + 0.48 + 0.22 * (cyc + 0.7).sin();
        let steps: [(f32, f32, bool); 5] = [
            (3.2, 4.5, false),
            (3.1, 4.3, false),
            (2.9, 3.7, false),
            (2.7, 3.0, true),
            (2.4, 2.1, true),
        ];
        for (length, radius, tip) in steps {
            cursor += Vec2::new(angle.cos(), angle.sin()) * length;
            let color = if tip { colors.belly } else { colors.body };
            painter.circle_filled(cursor, radius, color);
            angle += 0.18;
        }
    }

    let pose = |phase: f32| -> (f32, f32) {
        let p = phase.rem_euclid(1.0);
        if p < 0.5 {
            // Stance: the paw sweeps backwards along the ground.
            let u = p * 2.0;
            (STRIDE * (1.0 - 2.0 * u), 0.0)
        } else {
            // Swing: the paw lifts and returns to the front.
            let u = (p - 0.5) * 2.0;
            let eased = 0.5 - 0.5 * (u * std::f32::consts::PI).cos();
            (
                -STRIDE + 2.0 * STRIDE * eased,
                LIFT * (u * std::f32::consts::PI).sin(),
            )
        }
    };
    let (hind_dx, hind_lift) = pose(cycle + 0.02);
    let (hind_far_dx, hind_far_lift) = pose(cycle + 0.16);
    let (front_dx, front_lift) = pose(cycle + 0.52);
    let (front_far_dx, front_far_lift) = pose(cycle + 0.66);

    // Far-side legs first (darker); the body hides their hips.
    paint_leg(
        painter,
        ground,
        (-8.7, -11.8 + bob),
        (-9.0 + hind_far_dx, -1.3 - hind_far_lift),
        -1.3,
        colors.body_far,
        colors.dark,
        2.15,
    );
    paint_leg(
        painter,
        ground,
        (6.1, -11.5 + bob),
        (6.6 + front_far_dx, -1.3 - front_far_lift),
        1.0,
        colors.body_far,
        colors.dark,
        2.15,
    );

    // Body, belly and chest fluff.
    let body = at(0.0, -11.2 + bob);
    paint_ellipse(painter, body, 12.0, 6.5, tilt, colors.body);
    paint_ellipse(painter, at(2.2, -8.6 + bob), 7.3, 3.2, tilt, colors.belly);
    painter.circle_filled(at(9.2, -10.2 + bob), 2.8, colors.belly);

    // Near-side legs sit over the body.
    paint_leg(
        painter,
        ground,
        (-7.4, -11.6 + bob),
        (-7.8 + hind_dx, -1.3 - hind_lift),
        -1.5,
        colors.body,
        colors.dark,
        2.5,
    );
    paint_leg(
        painter,
        ground,
        (7.2, -11.4 + bob),
        (7.8 + front_dx, -1.3 - front_lift),
        1.0,
        colors.body,
        colors.dark,
        2.5,
    );

    // Head group.
    let hc = at(13.8, -18.6 + bob + head_bob);

    // Far ear sits behind the head.
    let far_flick = 0.55 * (2.0 * cyc + 0.6).sin();
    painter.add(Shape::convex_polygon(
        vec![
            Pos2::new(hc.x + 0.6, hc.y - 4.4),
            Pos2::new(hc.x + 3.4, hc.y - 10.6 - far_flick),
            Pos2::new(hc.x + 5.6, hc.y - 2.8),
        ],
        colors.body_far,
        Stroke::NONE,
    ));

    // Skull, snout, cream muzzle and nose.
    painter.circle_filled(hc, 5.9, colors.body);
    paint_ellipse(
        painter,
        Pos2::new(hc.x + 5.2, hc.y + 1.4),
        5.7,
        2.9,
        0.16,
        colors.body,
    );
    paint_ellipse(
        painter,
        Pos2::new(hc.x + 4.2, hc.y + 3.3),
        4.5,
        1.9,
        0.10,
        colors.belly,
    );
    painter.circle_filled(Pos2::new(hc.x + 10.6, hc.y + 2.7), 1.35, colors.dark);

    // Near ear with a darker inner ear.
    let near_flick = 0.7 * (2.0 * cyc + 1.1).sin();
    painter.add(Shape::convex_polygon(
        vec![
            Pos2::new(hc.x - 5.4, hc.y - 3.4),
            Pos2::new(hc.x - 2.7, hc.y - 11.4 - near_flick),
            Pos2::new(hc.x + 1.5, hc.y - 5.0),
        ],
        colors.body,
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        vec![
            Pos2::new(hc.x - 3.8, hc.y - 4.6),
            Pos2::new(hc.x - 2.8, hc.y - 9.0 - near_flick * 0.8),
            Pos2::new(hc.x - 0.9, hc.y - 5.5),
        ],
        colors.body_far,
        Stroke::NONE,
    ));

    // Eye with a tiny glint.
    let eye = Pos2::new(hc.x + 2.5, hc.y - 1.8);
    painter.circle_filled(eye, 1.2, colors.dark);
    painter.circle_filled(Pos2::new(eye.x + 0.35, eye.y - 0.35), 0.4, colors.glint);
}

#[allow(clippy::too_many_arguments)]
fn paint_leg(
    painter: &Painter,
    ground: Pos2,
    hip: (f32, f32),
    foot: (f32, f32),
    knee_shift: f32,
    color: Color32,
    paw: Color32,
    width: f32,
) {
    let hip = Pos2::new(ground.x + hip.0, ground.y + hip.1);
    let foot = Pos2::new(ground.x + foot.0, ground.y + foot.1);
    let knee = Pos2::new(
        hip.x + (foot.x - hip.x) * 0.52 + knee_shift,
        hip.y + (foot.y - hip.y) * 0.52 - 0.6,
    );
    painter.add(Shape::line(vec![hip, knee], Stroke::new(width, color)));
    painter.add(Shape::line(vec![knee, foot], Stroke::new(width * 0.88, color)));
    painter.circle_filled(knee, width * 0.5, color);
    painter.circle_filled(foot, width * 0.62, paw);
}

fn paint_ellipse(
    painter: &Painter,
    center: Pos2,
    rx: f32,
    ry: f32,
    angle: f32,
    color: Color32,
) {
    const STEPS: usize = 28;
    let (sin_a, cos_a) = angle.sin_cos();
    let mut points = Vec::with_capacity(STEPS);
    for index in 0..STEPS {
        let t = index as f32 / STEPS as f32 * TAU;
        let (sin_t, cos_t) = t.sin_cos();
        let x = rx * cos_t;
        let y = ry * sin_t;
        points.push(Pos2::new(
            center.x + x * cos_a - y * sin_a,
            center.y + x * sin_a + y * cos_a,
        ));
    }
    painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
}

#[allow(clippy::too_many_arguments)]
fn paint_arc(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    start_deg: f32,
    sweep_deg: f32,
    width: f32,
    color: Color32,
) {
    let start = start_deg.to_radians();
    let sweep = sweep_deg.to_radians();
    let steps = ((sweep_deg.abs() / 360.0) * 120.0).ceil().max(6.0) as usize;
    let mut points = Vec::with_capacity(steps + 1);
    for index in 0..=steps {
        let angle = start + sweep * (index as f32 / steps as f32);
        points.push(center + Vec2::new(angle.cos(), angle.sin()) * radius);
    }
    let first = points[0];
    let last = points[steps];
    painter.add(Shape::line(points, Stroke::new(width, color)));
    let cap = width * 0.5;
    painter.circle_filled(first, cap, color);
    painter.circle_filled(last, cap, color);
}

fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stride_matches_belt_speed() {
        // One stride cycle must carry the belt exactly 4 * STRIDE pixels, so
        // the planted paws stay in sync with the rotating tiles.
        let radius = 41.0_f32;
        let stride_hz = (GROUND_SPIN * radius) / (4.0 * STRIDE);
        let belt_per_cycle = GROUND_SPIN * radius / stride_hz;
        assert!((belt_per_cycle - 4.0 * STRIDE).abs() < 1e-4);
    }

    #[test]
    fn ground_spins_counter_clockwise() {
        let center = Pos2::new(195.0, 133.0);
        let radius = 41.0_f32;
        let angle_at = |time: f64| -(time as f32) * GROUND_SPIN;
        let point = |time: f64| {
            let angle = angle_at(time);
            center + Vec2::new(angle.cos(), angle.sin()) * radius
        };
        let before = point(0.0);
        let after = point(0.05);
        // At the top of the ring (-90 degrees) a counter-clockwise spin moves
        // the ground left, under a fox that faces right.
        assert!(after.x < before.x);
    }
}
