use std::fs;
use std::path::{Path, PathBuf};

// All user-facing customization. Persisted to cs2-esp.ini next to the exe.
#[derive(Clone, Debug)]
pub struct Settings {
    pub esp_enabled: bool,
    pub show_teammates: bool,
    pub max_distance: f32, // meters

    // Box: 0 = off, 1 = full, 2 = corner
    pub box_style: u8,
    pub box_fill: bool,
    pub fill_alpha: f32,
    pub corner_scale: f32, // corner arm length as a fraction of box height

    // Skeleton: 0 = off, 1 = lines, 2 = joints (lines + dots)
    pub skeleton_style: u8,

    // Snaplines: 0 = off, 1 = bottom, 2 = top, 3 = crosshair
    pub snapline_origin: u8,
    pub head_circle: bool,
    pub health_bar: bool,
    pub name: bool,
    pub distance: bool,

    pub line_thickness: f32,
    pub text_scale: f32,
    pub enemy_color: [f32; 3],
    pub team_color: [f32; 3],

    pub read_hz: u32,
    pub fps_cap: u32, // 0 = V-Sync
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            esp_enabled: true,
            show_teammates: false,
            max_distance: 150.0,
            box_style: 1,
            box_fill: false,
            fill_alpha: 0.12,
            corner_scale: 0.28,
            skeleton_style: 1,
            snapline_origin: 0,
            head_circle: false,
            health_bar: true,
            name: true,
            distance: true,
            line_thickness: 1.6,
            text_scale: 1.0,
            enemy_color: [1.0, 0.32, 0.32],
            team_color: [0.35, 0.65, 1.0],
            read_hz: 240,
            fps_cap: 0,
        }
    }
}

impl Settings {
    pub fn sanitize(&mut self) {
        self.max_distance = self.max_distance.clamp(10.0, 1000.0);
        self.box_style = self.box_style.min(2);
        self.skeleton_style = self.skeleton_style.min(2);
        self.snapline_origin = self.snapline_origin.min(3);
        self.fill_alpha = self.fill_alpha.clamp(0.0, 0.6);
        self.corner_scale = self.corner_scale.clamp(0.1, 0.5);
        self.line_thickness = self.line_thickness.clamp(1.0, 4.0);
        self.text_scale = self.text_scale.clamp(0.6, 2.0);
        for c in [&mut self.enemy_color, &mut self.team_color] {
            for v in c.iter_mut() {
                *v = v.clamp(0.0, 1.0);
            }
        }
        self.read_hz = self.read_hz.clamp(30, 300);
        if self.fps_cap != 0 {
            self.fps_cap = self.fps_cap.clamp(30, 480);
        }
    }

    pub fn load(path: &Path) -> Settings {
        let mut s = Settings::default();
        let Ok(text) = fs::read_to_string(path) else {
            return s;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim();
            match key {
                "esp_enabled" => s.esp_enabled = parse_bool(value).unwrap_or(s.esp_enabled),
                "show_teammates" => s.show_teammates = parse_bool(value).unwrap_or(s.show_teammates),
                "max_distance" => s.max_distance = parse_f32(value).unwrap_or(s.max_distance),
                "box_style" => s.box_style = parse_u32(value).map(|v| v as u8).unwrap_or(s.box_style),
                "box_fill" => s.box_fill = parse_bool(value).unwrap_or(s.box_fill),
                "fill_alpha" => s.fill_alpha = parse_f32(value).unwrap_or(s.fill_alpha),
                "corner_scale" => s.corner_scale = parse_f32(value).unwrap_or(s.corner_scale),
                "skeleton_style" => {
                    s.skeleton_style = parse_u32(value).map(|v| v as u8).unwrap_or(s.skeleton_style)
                }
                "snapline_origin" => {
                    s.snapline_origin = parse_u32(value).map(|v| v as u8).unwrap_or(s.snapline_origin)
                }
                "head_circle" => s.head_circle = parse_bool(value).unwrap_or(s.head_circle),
                "health_bar" => s.health_bar = parse_bool(value).unwrap_or(s.health_bar),
                "name" => s.name = parse_bool(value).unwrap_or(s.name),
                "distance" => s.distance = parse_bool(value).unwrap_or(s.distance),
                "line_thickness" => s.line_thickness = parse_f32(value).unwrap_or(s.line_thickness),
                "text_scale" => s.text_scale = parse_f32(value).unwrap_or(s.text_scale),
                "enemy_color" => {
                    if let Some(c) = parse_rgb(value) {
                        s.enemy_color = c;
                    }
                }
                "team_color" => {
                    if let Some(c) = parse_rgb(value) {
                        s.team_color = c;
                    }
                }
                "read_hz" => s.read_hz = parse_u32(value).unwrap_or(s.read_hz),
                "fps_cap" => s.fps_cap = parse_u32(value).unwrap_or(s.fps_cap),
                _ => {}
            }
        }
        s.sanitize();
        s
    }

    pub fn save(&self, path: &Path) {
        let c = |v: [f32; 3]| format!("{:.3},{:.3},{:.3}", v[0], v[1], v[2]);
        let text = format!(
            "# cs2 esp settings\n\
             esp_enabled={}\n\
             show_teammates={}\n\
             max_distance={:.1}\n\
             box_style={}\n\
             box_fill={}\n\
             fill_alpha={:.3}\n\
             corner_scale={:.3}\n\
             skeleton_style={}\n\
             snapline_origin={}\n\
             head_circle={}\n\
             health_bar={}\n\
             name={}\n\
             distance={}\n\
             line_thickness={:.2}\n\
             text_scale={:.2}\n\
             enemy_color={}\n\
             team_color={}\n\
             read_hz={}\n\
             fps_cap={}\n",
            self.esp_enabled,
            self.show_teammates,
            self.max_distance,
            self.box_style,
            self.box_fill,
            self.fill_alpha,
            self.corner_scale,
            self.skeleton_style,
            self.snapline_origin,
            self.head_circle,
            self.health_bar,
            self.name,
            self.distance,
            self.line_thickness,
            self.text_scale,
            c(self.enemy_color),
            c(self.team_color),
            self.read_hz,
            self.fps_cap,
        );
        let _ = fs::write(path, text);
    }
}

pub fn settings_path() -> PathBuf {
    let mut buffer = [0u16; 260];
    let len = unsafe {
        windows::Win32::System::LibraryLoader::GetModuleFileNameW(
            None,
            &mut buffer,
        )
    } as usize;
    let exe = String::from_utf16_lossy(&buffer[..len.min(buffer.len())]);
    let dir = Path::new(&exe).parent().map(|p| p.to_path_buf()).unwrap_or_default();
    dir.join("cs2-esp.ini")
}

fn parse_bool(v: &str) -> Option<bool> {
    match v {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn parse_f32(v: &str) -> Option<f32> {
    v.parse::<f32>().ok().filter(|x| x.is_finite())
}

fn parse_u32(v: &str) -> Option<u32> {
    v.parse::<u32>().ok()
}

fn parse_rgb(v: &str) -> Option<[f32; 3]> {
    let mut out = [0f32; 3];
    let parts: Vec<&str> = v.split(',').collect();
    if parts.len() != 3 {
        return None;
    }
    for (i, part) in parts.iter().enumerate() {
        out[i] = parse_f32(part.trim())?.clamp(0.0, 1.0);
    }
    Some(out)
}
