use crate::gfx::{Color, Overlay};
use crate::math::Vec2;
use crate::settings::Settings;

const PANEL_W: f32 = 356.0;
const PANEL_H: f32 = 34.0 + 22.0 + 23.0 * 21.0 + 3.0 * 23.0 + 38.0;

#[derive(Clone, Copy, Default)]
pub struct Mouse {
    pub pos: Vec2,
    pub down: bool,
    pub pressed: bool,
}

pub struct Menu {
    pub open: bool,
    pos: Vec2,
    dragging: bool,
    grab: Vec2,
    drag_slider: Option<u32>,
    pub exit_requested: bool,
    pub reset_requested: bool,
}

impl Menu {
    pub fn new() -> Menu {
        Menu {
            open: true,
            pos: Vec2::new(32.0, 32.0),
            dragging: false,
            grab: Vec2::default(),
            drag_slider: None,
            exit_requested: false,
            reset_requested: false,
        }
    }

    // True when the cursor is over the menu panel (with a small margin).
    pub fn contains(&self, p: Vec2) -> bool {
        p.x >= self.pos.x - 4.0
            && p.x <= self.pos.x + PANEL_W + 4.0
            && p.y >= self.pos.y - 4.0
            && p.y <= self.pos.y + PANEL_H + 4.0
    }

    pub fn draw(&mut self, ov: &mut Overlay, s: &mut Settings, mouse: &Mouse, status: &str) {
        if !mouse.down {
            self.drag_slider = None;
        }

        let w = PANEL_W;
        let pad = 12.0f32;
        let row = 21.0f32;
        let section_h = 23.0f32;
        let header = 34.0f32;
        let height = PANEL_H;

        // Drag by the title bar.
        let header_hit = mouse.pos.x >= self.pos.x
            && mouse.pos.x <= self.pos.x + w
            && mouse.pos.y >= self.pos.y
            && mouse.pos.y <= self.pos.y + header;
        if self.dragging {
            if mouse.down {
                let max_x = (ov.width() as f32 - 80.0).max(0.0);
                let max_y = (ov.height() as f32 - 40.0).max(0.0);
                self.pos.x = (mouse.pos.x - self.grab.x).clamp(0.0, max_x);
                self.pos.y = (mouse.pos.y - self.grab.y).clamp(0.0, max_y);
            } else {
                self.dragging = false;
            }
        } else if mouse.pressed && header_hit {
            self.dragging = true;
            self.grab = Vec2::new(mouse.pos.x - self.pos.x, mouse.pos.y - self.pos.y);
        }

        let px = self.pos.x;
        let py = self.pos.y;

        // Panel background.
        ov.fill_rect(px + 4.0, py + 5.0, w, height, Color::rgba(0.0, 0.0, 0.0, 0.35));
        ov.fill_rect(px, py, w, height, Color::rgba(0.055, 0.065, 0.085, 0.96));
        ov.fill_rect(px, py, w, header, Color::rgba(0.10, 0.12, 0.17, 0.98));
        ov.fill_rect(px, py + header - 1.0, w, 1.0, Color::rgba(0.42, 0.72, 1.0, 0.55));
        ov.frame_rect(px, py, w, height, 1.0, Color::rgba(1.0, 1.0, 1.0, 0.08));

        let accent = Color::rgb(0.42, 0.72, 1.0);
        ov.text(px + pad, py + 8.0, 1.0, accent, "CS2 EXTERNAL ESP");
        let hint = "INSERT";
        let hw = ov.text_width(hint, 0.7);
        ov.text(
            px + w - pad - hw,
            py + 11.0,
            0.7,
            Color::rgba(0.55, 0.58, 0.66, 1.0),
            hint,
        );

        let x = px + pad;
        let iw = w - pad * 2.0;
        let mut cy = py + header + 8.0;

        let mut ui = Ui {
            ov,
            mouse,
            drag: &mut self.drag_slider,
            next_id: 0,
        };

        let status_short: String = status.chars().take(50).collect();
        ui.ov
            .text(x, cy + 1.0, 0.72, Color::rgba(0.68, 0.72, 0.80, 1.0), &status_short);
        cy += 19.0;

        // ---- master + ESP elements ----
        ui.checkbox(x, cy, iw, "ESP enabled", &mut s.esp_enabled);
        cy += row;

        ui.section(x, cy, "ESP");
        cy += section_h;

        ui.selector(x, cy, iw, "Box style", &["Off", "Full", "Corner"], &mut s.box_style);
        cy += row;
        ui.checkbox(x, cy, iw, "Box fill", &mut s.box_fill);
        cy += row;
        let mut v = s.fill_alpha * 100.0;
        if ui.slider(x, cy, iw, "Fill opacity %", &mut v, 0.0, 60.0, 0) {
            s.fill_alpha = v / 100.0;
        }
        cy += row;
        ui.selector(x, cy, iw, "Skeleton", &["Off", "Lines", "Joints"], &mut s.skeleton_style);
        cy += row;
        ui.selector(x, cy, iw, "Snaplines", &["Off", "Bottom", "Top", "Cross"], &mut s.snapline_origin);
        cy += row;
        ui.checkbox(x, cy, iw, "Head circle", &mut s.head_circle);
        cy += row;
        ui.checkbox(x, cy, iw, "Health bar", &mut s.health_bar);
        cy += row;
        ui.checkbox(x, cy, iw, "Name", &mut s.name);
        cy += row;
        ui.checkbox(x, cy, iw, "Distance", &mut s.distance);
        cy += row;
        ui.checkbox(x, cy, iw, "Show teammates", &mut s.show_teammates);
        cy += row;
        let mut v = s.max_distance;
        if ui.slider(x, cy, iw, "Max distance m", &mut v, 10.0, 1000.0, 0) {
            s.max_distance = v;
        }
        cy += row;
        let mut v = s.line_thickness;
        if ui.slider(x, cy, iw, "Line thickness", &mut v, 1.0, 4.0, 2) {
            s.line_thickness = v;
        }
        cy += row;
        let mut v = s.corner_scale * 100.0;
        if ui.slider(x, cy, iw, "Corner length %", &mut v, 10.0, 50.0, 0) {
            s.corner_scale = v / 100.0;
        }
        cy += row;
        let mut v = s.text_scale;
        if ui.slider(x, cy, iw, "Text scale", &mut v, 0.6, 2.0, 2) {
            s.text_scale = v;
        }
        cy += row;

        // ---- colors ----
        ui.section(x, cy, "COLORS");
        let sw_x = x + iw - 44.0;
        ui.ov.fill_rect(sw_x, cy + 4.0, 18.0, 12.0, Color::from_rgb(s.enemy_color, 1.0));
        ui.ov.fill_rect(sw_x + 22.0, cy + 4.0, 18.0, 12.0, Color::from_rgb(s.team_color, 1.0));
        cy += section_h;

        for (chan, label) in ["Enemy red", "Enemy green", "Enemy blue"].iter().enumerate() {
            let mut v = s.enemy_color[chan] * 100.0;
            if ui.slider(x, cy, iw, label, &mut v, 0.0, 100.0, 0) {
                s.enemy_color[chan] = v / 100.0;
            }
            cy += row;
        }
        for (chan, label) in ["Team red", "Team green", "Team blue"].iter().enumerate() {
            let mut v = s.team_color[chan] * 100.0;
            if ui.slider(x, cy, iw, label, &mut v, 0.0, 100.0, 0) {
                s.team_color[chan] = v / 100.0;
            }
            cy += row;
        }

        // ---- performance ----
        ui.section(x, cy, "PERFORMANCE");
        cy += section_h;
        let mut v = s.read_hz as f32;
        if ui.slider(x, cy, iw, "Read rate Hz", &mut v, 30.0, 300.0, 0) {
            s.read_hz = v.round() as u32;
        }
        cy += row;
        const FPS_VALUES: [u32; 5] = [0, 60, 120, 144, 240];
        let mut fps_idx: u8 = match s.fps_cap {
            0 => 0,
            c if c <= 60 => 1,
            c if c <= 120 => 2,
            c if c <= 144 => 3,
            _ => 4,
        };
        if ui.selector(x, cy, iw, "Frame cap", &["Sync", "60", "120", "144", "240"], &mut fps_idx) {
            s.fps_cap = FPS_VALUES[fps_idx as usize];
        }
        cy += row + 2.0;

        // ---- footer ----
        let bh = 24.0;
        let reset_w = 112.0;
        let save_w = iw - reset_w - 6.0;
        if ui.button(x, cy, reset_w, bh, "Reset defaults") {
            self.reset_requested = true;
        }
        if ui.button(x + reset_w + 6.0, cy, save_w, bh, "Save & exit") {
            self.exit_requested = true;
        }
    }
}

struct Ui<'a> {
    ov: &'a mut Overlay,
    mouse: &'a Mouse,
    drag: &'a mut Option<u32>,
    next_id: u32,
}

const TEXT: Color = Color::rgba(0.92, 0.93, 0.96, 1.0);
const DIM: Color = Color::rgba(0.70, 0.73, 0.80, 1.0);
const ACCENT: Color = Color::rgb(0.42, 0.72, 1.0);
const CONTROL_BG: Color = Color::rgba(0.16, 0.18, 0.23, 1.0);
const CONTROL_BG_HOVER: Color = Color::rgba(0.26, 0.29, 0.36, 1.0);
const CONTROL_BORDER: Color = Color::rgba(0.38, 0.42, 0.52, 1.0);

impl<'a> Ui<'a> {
    fn id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn hover(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        let p = self.mouse.pos;
        p.x >= x && p.x <= x + w && p.y >= y && p.y <= y + h
    }

    fn section(&mut self, x: f32, y: f32, label: &str) {
        self.ov.fill_rect(x, y + 7.0, 2.5, 9.0, ACCENT);
        self.ov.text(x + 8.0, y + 2.0, 0.72, Color::rgba(0.55, 0.78, 1.0, 1.0), label);
    }

    fn checkbox(&mut self, x: f32, y: f32, w: f32, label: &str, value: &mut bool) -> bool {
        let hovered = self.hover(x, y, w, 20.0);
        if hovered {
            self.ov.fill_rect(x, y, w, 20.0, Color::rgba(1.0, 1.0, 1.0, 0.05));
        }
        self.ov.text(x + 2.0, y + 2.0, 0.78, TEXT, label);
        let bx = x + w - 17.0;
        let by = y + 2.0;
        let bs = 16.0;
        self.ov.frame_rect(bx, by, bs, bs, 1.4, CONTROL_BORDER);
        if *value {
            self.ov.fill_rect(bx + 3.0, by + 3.0, bs - 6.0, bs - 6.0, ACCENT);
        }
        if hovered && self.mouse.pressed {
            *value = !*value;
            return true;
        }
        false
    }

    #[allow(clippy::too_many_arguments)]
    fn slider(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        label: &str,
        value: &mut f32,
        min: f32,
        max: f32,
        decimals: u32,
    ) -> bool {
        let id = self.id();
        let tx = x + w - 186.0;
        let tw = 118.0;
        let ty = y + 8.5;
        let th = 5.0;

        let hit = self.hover(tx - 8.0, y, tw + 16.0, 21.0);
        if self.mouse.pressed && hit {
            *self.drag = Some(id);
        }
        let active = *self.drag == Some(id) && self.mouse.down;
        let mut changed = false;
        if active && max > min {
            let t = ((self.mouse.pos.x - tx) / tw).clamp(0.0, 1.0);
            let new_value = min + (max - min) * t;
            if (new_value - *value).abs() > 1e-6 {
                *value = new_value;
                changed = true;
            }
        }

        let t = if max > min {
            ((*value - min) / (max - min)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.ov.text(x, y + 2.0, 0.78, TEXT, label);
        self.ov.fill_rect(tx, ty, tw, th, Color::rgba(0.18, 0.20, 0.26, 1.0));
        self.ov.fill_rect(tx, ty, tw * t, th, ACCENT);
        let knob_x = tx + tw * t;
        self.ov.fill_rect(
            knob_x - 3.0,
            ty - 3.0,
            6.0,
            th + 6.0,
            Color::rgb(0.95, 0.97, 1.0),
        );

        let text = format!("{:.*}", decimals as usize, *value);
        let vw = self.ov.text_width(&text, 0.72);
        self.ov.text(x + w - vw, y + 3.0, 0.72, DIM, &text);
        changed
    }

    fn selector(&mut self, x: f32, y: f32, w: f32, label: &str, options: &[&str], value: &mut u8) -> bool {
        let n = options.len() as f32;
        let sw = 214.0;
        let sx = x + w - sw;
        let gap = 3.0;
        let seg_w = (sw - gap * (n - 1.0)) / n.max(1.0);
        let h = 17.0;
        let sy = y + 1.0;

        self.ov.text(x, y + 2.0, 0.78, TEXT, label);
        let mut changed = false;
        for (i, opt) in options.iter().enumerate() {
            let bx = sx + (seg_w + gap) * i as f32;
            let selected = *value == i as u8;
            let hovered = self.hover(bx, sy, seg_w, h);
            let bg = if selected {
                Color::rgba(0.24, 0.48, 0.86, 1.0)
            } else if hovered {
                CONTROL_BG_HOVER
            } else {
                CONTROL_BG
            };
            self.ov.fill_rect(bx, sy, seg_w, h, bg);
            let tw = self.ov.text_width(opt, 0.68);
            self.ov.text(
                bx + (seg_w - tw) * 0.5,
                sy + 2.0,
                0.68,
                Color::rgb(0.93, 0.95, 0.98),
                opt,
            );
            if self.mouse.pressed && hovered && !selected {
                *value = i as u8;
                changed = true;
            }
        }
        changed
    }

    fn button(&mut self, x: f32, y: f32, w: f32, h: f32, label: &str) -> bool {
        let hovered = self.hover(x, y, w, h);
        let bg = if hovered {
            Color::rgba(0.24, 0.48, 0.86, 1.0)
        } else {
            CONTROL_BG
        };
        self.ov.fill_rect(x, y, w, h, bg);
        let tw = self.ov.text_width(label, 0.76);
        self.ov.text(
            x + (w - tw) * 0.5,
            y + (h - self.ov.line_height() * 0.76) * 0.5 + 1.0,
            0.76,
            Color::rgb(0.93, 0.95, 0.98),
            label,
        );
        hovered && self.mouse.pressed
    }
}
