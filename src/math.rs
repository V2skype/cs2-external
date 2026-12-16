#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }

    pub fn sub(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }

    pub fn add(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }

    pub fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }
}

// Source-engine style view matrix, row-major: row 3 is the translation row.
pub type ViewMatrix = [[f32; 4]; 4];

pub fn world_to_screen(world: Vec3, view: &ViewMatrix, width: f32, height: f32) -> Option<Vec2> {
    if width <= 0.0 || height <= 0.0 || !world.finite() {
        return None;
    }
    let clip_w = world.x * view[3][0] + world.y * view[3][1] + world.z * view[3][2] + view[3][3];
    if clip_w < 0.01 {
        return None;
    }
    let clip_x = world.x * view[0][0] + world.y * view[0][1] + world.z * view[0][2] + view[0][3];
    let clip_y = world.x * view[1][0] + world.y * view[1][1] + world.z * view[1][2] + view[1][3];

    let ndc_x = clip_x / clip_w;
    let ndc_y = clip_y / clip_w;
    let x = width * 0.5 * (1.0 + ndc_x);
    let y = height * 0.5 * (1.0 - ndc_y);
    if x.is_finite() && y.is_finite() {
        Some(Vec2::new(x, y))
    } else {
        None
    }
}
