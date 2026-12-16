use crate::config::*;
use crate::game::{Player, Snapshot};
use crate::gfx::{Color, Overlay};
use crate::math::{world_to_screen, Vec2, Vec3, ViewMatrix};
use crate::settings::Settings;

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

// Health bar color: red at low health, green at full.
fn health_color(ratio: f32) -> Color {
    Color::rgb(lerp(0.95, 0.25, ratio), lerp(0.18, 0.9, ratio), 0.22)
}

pub fn draw_esp(ov: &mut Overlay, snap: &Snapshot, s: &Settings, view: &ViewMatrix) {
    if !snap.valid {
        return;
    }
    let w = ov.width() as f32;
    let h = ov.height() as f32;
    let t = s.line_thickness;
    let ts = s.text_scale;
    let text_h = ov.line_height() * ts;
    let shadow = Color::rgba(0.0, 0.0, 0.0, 0.85);
    let shadow_t = t + 2.0;

    for p in &snap.players {
        draw_player(ov, snap, s, p, view, w, h, t, ts, text_h, shadow, shadow_t);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_player(
    ov: &mut Overlay,
    snap: &Snapshot,
    s: &Settings,
    p: &Player,
    view: &ViewMatrix,
    w: f32,
    h: f32,
    t: f32,
    ts: f32,
    text_h: f32,
    shadow: Color,
    shadow_t: f32,
) {
    let teammate = snap.local_team != 0 && p.team == snap.local_team;
    if teammate && !s.show_teammates {
        return;
    }
    if p.distance * UNITS_TO_METERS > s.max_distance {
        return;
    }

    let base = if teammate { s.team_color } else { s.enemy_color };
    let color = Color::from_rgb(base, 1.0);

    let Some(feet) = world_to_screen(p.origin, view, w, h) else {
        return;
    };

    // Head top from the skeleton when available, otherwise the fixed standing height.
    let head_world = if p.bones.len() >= 8 {
        p.bones[7].add(Vec3::new(0.0, 0.0, HEAD_BONE_TOP_OFFSET))
    } else {
        p.origin.add(Vec3::new(0.0, 0.0, PLAYER_HEIGHT))
    };
    let Some(head) = world_to_screen(head_world, view, w, h) else {
        return;
    };

    let box_h = feet.y - head.y;
    if !(4.0..=h * 1.5).contains(&box_h) {
        return;
    }
    let box_w = box_h * 0.45;
    let x = feet.x - box_w * 0.5;
    let y = head.y;
    let cx = feet.x;

    // --- snaplines (drawn first so everything else stays on top) ---
    let snap_origin = match s.snapline_origin {
        1 => Some(Vec2::new(w * 0.5, h)),
        2 => Some(Vec2::new(w * 0.5, 0.0)),
        3 => Some(Vec2::new(w * 0.5, h * 0.5)),
        _ => None,
    };
    if let Some(origin) = snap_origin {
        let target = Vec2::new(cx, feet.y);
        ov.line(origin, target, shadow_t, shadow);
        ov.line(origin, target, t, color.with_alpha(0.92));
    }

    // --- box ---
    if s.box_style != 0 {
        if s.box_fill {
            ov.fill_rect(x, y, box_w, box_h, color.with_alpha(s.fill_alpha));
        }
        match s.box_style {
            1 => {
                let e = t * 0.5 + 1.0;
                ov.frame_rect(x - e, y - e, box_w + 2.0 * e, box_h + 2.0 * e, t + 2.0, shadow);
                ov.frame_rect(x, y, box_w, box_h, t, color);
            }
            _ => {
                let e = 1.5;
                let arm = box_h * s.corner_scale;
                ov.corner_box(x - e, y - e, box_w + 2.0 * e, box_h + 2.0 * e, t + 2.0, arm + e, shadow);
                ov.corner_box(x, y, box_w, box_h, t, arm, color);
            }
        }
    }

    // --- skeleton ---
    if s.skeleton_style != 0 && p.bones.len() >= BONE_COUNT {
        let screen: Vec<Option<Vec2>> = p
            .bones
            .iter()
            .map(|b| world_to_screen(*b, view, w, h))
            .collect();
        for &(a, b) in BONE_PAIRS.iter() {
            let (Some(pa), Some(pb)) = (screen[a], screen[b]) else {
                continue;
            };
            ov.line(pa, pb, shadow_t, shadow);
        }
        for &(a, b) in BONE_PAIRS.iter() {
            let (Some(pa), Some(pb)) = (screen[a], screen[b]) else {
                continue;
            };
            ov.line(pa, pb, t, color);
        }
        if s.skeleton_style == 2 {
            let r = t + 1.0;
            let mut drawn = [false; BONE_COUNT];
            for &(a, b) in BONE_PAIRS.iter() {
                for idx in [a, b] {
                    if drawn[idx] {
                        continue;
                    }
                    drawn[idx] = true;
                    if let Some(pt) = screen[idx] {
                        ov.dot(pt, r + 1.5, shadow);
                        ov.dot(pt, r, color);
                    }
                }
            }
        }
    }

    // --- head circle ---
    if s.head_circle {
        if let Some(head_pt) = world_to_screen(head_world, view, w, h) {
            let radius = (box_h * 0.075).max(4.0);
            ov.circle(head_pt, radius, t + 2.0, shadow, 24);
            ov.circle(head_pt, radius, t, color, 24);
        }
    }

    // --- health bar ---
    if s.health_bar {
        let ratio = (p.health as f32 / 100.0).clamp(0.0, 1.0);
        let bar_w = (4.0 * ts).max(3.0);
        let bx = x - bar_w - 4.0 * ts;
        let by = y;
        let bh = box_h;
        ov.fill_rect(bx - 1.0, by - 1.0, bar_w + 2.0, bh + 2.0, Color::rgba(0.0, 0.0, 0.0, 0.65));
        let fill_h = ((bh - 2.0) * ratio).max(0.0);
        ov.fill_rect(bx, by + (bh - 1.0) - fill_h, bar_w, fill_h, health_color(ratio));
    }

    // --- name ---
    if s.name && !p.name.is_empty() {
        ov.text_centered(cx, y - text_h - 2.0, ts, Color::rgb(0.96, 0.97, 1.0), &p.name);
    }

    // --- distance ---
    if s.distance {
        let text = format!("{:.0}m", p.distance * UNITS_TO_METERS);
        ov.text_centered(cx, feet.y + 3.0, ts, Color::rgb(0.96, 0.97, 1.0), &text);
    }
}
