use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};

use crate::config::*;
use crate::math::{Vec3, ViewMatrix};
use crate::memory::Process;

#[derive(Clone, Default)]
pub struct Player {
    pub name: String,
    pub origin: Vec3,
    pub health: i32,
    pub team: u8,
    pub distance: f32,
    pub bones: Vec<Vec3>,
}

#[derive(Clone)]
pub struct Snapshot {
    pub valid: bool,
    pub status: String,
    pub pid: u32,
    pub local_team: u8,
    pub local_origin: Vec3,
    pub view_matrix: ViewMatrix,
    pub players: Vec<Player>,
    pub bone_offset: Option<u64>,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            valid: false,
            status: "waiting for cs2.exe".to_string(),
            pid: 0,
            local_team: 0,
            local_origin: Vec3::default(),
            view_matrix: [[0.0; 4]; 4],
            players: Vec::new(),
            bone_offset: None,
        }
    }
}

// Shared handle to the game process so the render thread can read the view
// matrix right before drawing: camera rotation is then never stale, which is
// what made the ESP trail during fast turns.
pub struct ProcessLink {
    process: Mutex<Option<Arc<Process>>>,
    client_base: AtomicU64,
    client_size: AtomicU64,
}

impl ProcessLink {
    pub fn new() -> ProcessLink {
        ProcessLink {
            process: Mutex::new(None),
            client_base: AtomicU64::new(0),
            client_size: AtomicU64::new(0),
        }
    }

    pub fn view_matrix(&self) -> Option<ViewMatrix> {
        let base = self.client_base.load(Ordering::Relaxed);
        if base == 0 {
            return None;
        }
        let guard = self.process.lock().ok()?;
        let p = guard.as_ref()?;
        read_view_matrix(p, base + DW_VIEW_MATRIX)
    }

    fn set_process(&self, p: Option<Arc<Process>>) {
        if let Ok(mut g) = self.process.lock() {
            *g = p;
        }
    }

    fn set_client(&self, base: u64, size: u64) {
        self.client_base.store(base, Ordering::Relaxed);
        self.client_size.store(size, Ordering::Relaxed);
    }
}

// Live settings the reader needs to skip work that cannot be drawn anyway.
pub struct ReadOptions {
    pub esp_enabled: AtomicBool,
    pub show_teammates: AtomicBool,
    pub max_distance_bits: AtomicU32, // f32 bits, meters
}

impl ReadOptions {
    pub fn new() -> ReadOptions {
        ReadOptions {
            esp_enabled: AtomicBool::new(true),
            show_teammates: AtomicBool::new(false),
            max_distance_bits: AtomicU32::new(150.0f32.to_bits()),
        }
    }

    pub fn set_max_distance(&self, meters: f32) {
        self.max_distance_bits.store(meters.to_bits(), Ordering::Relaxed);
    }

    pub fn max_distance(&self) -> f32 {
        f32::from_bits(self.max_distance_bits.load(Ordering::Relaxed))
    }
}

// Hybrid wait: sleep while far from the deadline, spin only the last few
// hundred microseconds. Works together with the process's 1 ms timer period
// so a 240 Hz loop is not rounded to the ~15.6 ms system tick.
pub fn wait_until(deadline: Instant) {
    loop {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let remaining = deadline - now;
        if remaining > Duration::from_micros(180) {
            thread::sleep(remaining - Duration::from_micros(120));
        } else {
            std::hint::spin_loop();
        }
    }
}

// Spawns the memory reader. Reads game state at read_hz on its own thread and
// publishes a snapshot; the render thread never blocks on game reads except
// for the single view-matrix read per frame.
pub fn spawn_reader(
    shared: Arc<Mutex<Snapshot>>,
    stop: Arc<AtomicBool>,
    read_hz: Arc<AtomicU32>,
    link: Arc<ProcessLink>,
    opts: Arc<ReadOptions>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        unsafe {
            // Below normal: memory reads must never compete with the game.
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        }
        let mut process: Option<Arc<Process>> = None;
        let mut reader: Option<Reader> = None;
        let mut next_attach = Instant::now();

        while !stop.load(Ordering::Relaxed) {
            let started = Instant::now();

            if let Some(p) = &process {
                if !p.alive() {
                    process = None;
                    reader = None;
                    link.set_process(None);
                    link.set_client(0, 0);
                }
            }
            if process.is_none() && started >= next_attach {
                next_attach = started + Duration::from_millis(1000);
                if let Some(p) = Process::attach(TARGET_PROCESS) {
                    let p = Arc::new(p);
                    link.set_process(Some(p.clone()));
                    process = Some(p);
                    reader = None;
                }
            }

            let mut snap = Snapshot::default();
            match (&process, &mut reader) {
                (Some(p), slot) => {
                    snap.pid = p.pid();
                    if slot.is_none() {
                        if let Some((base, size)) = p.module(CLIENT_MODULE) {
                            link.set_client(base, size);
                            *slot = Some(Reader::new(p.clone(), base, size));
                        }
                    }
                    match slot {
                        Some(rd) => {
                            rd.read_snapshot(&opts, &mut snap);
                            snap.bone_offset = rd.bone_offset;
                        }
                        None => snap.status = "waiting for client.dll".to_string(),
                    }
                }
                (None, _) => snap.status = "waiting for cs2.exe".to_string(),
            }

            if let Ok(mut guard) = shared.lock() {
                *guard = snap;
            }

            let hz = read_hz.load(Ordering::Relaxed).clamp(10, 500);
            let frame = Duration::from_secs_f32(1.0 / hz as f32);
            wait_until(started + frame);
        }
    })
}

fn valid_ptr(p: u64) -> bool {
    p >= 0x1_0000 && p < 0x0000_8000_0000_0000
}

fn read_view_matrix(process: &Process, address: u64) -> Option<ViewMatrix> {
    let mut raw = [0u8; 64];
    if !process.read(address, &mut raw) {
        return None;
    }
    let mut m = [[0f32; 4]; 4];
    for (r, row) in m.iter_mut().enumerate() {
        for (c, cell) in row.iter_mut().enumerate() {
            let i = (r * 4 + c) * 4;
            *cell = f32::from_le_bytes([raw[i], raw[i + 1], raw[i + 2], raw[i + 3]]);
            if !cell.is_finite() {
                return None;
            }
        }
    }
    Some(m)
}

fn read_player_name(process: &Process, controller: u64) -> String {
    let mut raw = [0u8; MAX_NAME_BYTES];
    if !process.read(controller + M_ISZ_PLAYER_NAME, &mut raw) {
        return String::new();
    }
    raw.iter()
        .take_while(|&&c| c != 0)
        .filter(|&&c| c >= 0x20)
        .map(|&c| c as char)
        .take(MAX_NAME_BYTES)
        .collect()
}

// Validates a bone-array pointer candidate against the player's feet origin:
// pelvis must sit ~1-2 ft above the feet, head ~3-6 ft above, both roughly
// above the same spot. Rejects wrong candidates and garbage pointers.
fn bones_plausible(bones: &[Vec3], origin: Vec3) -> bool {
    if bones.len() <= 7 {
        return false;
    }
    let pelvis = bones[1];
    let head = bones[7];
    let pelvis_dz = pelvis.z - origin.z;
    let head_dz = head.z - origin.z;
    let pelvis_h = ((pelvis.x - origin.x).powi(2) + (pelvis.y - origin.y).powi(2)).sqrt();
    let head_h = ((head.x - origin.x).powi(2) + (head.y - origin.y).powi(2)).sqrt();
    (8.0..60.0).contains(&pelvis_dz)
        && (30.0..90.0).contains(&head_dz)
        && pelvis_h < 48.0
        && head_h < 48.0
}

fn read_bones_from(process: &Process, array: u64, origin: Vec3) -> Option<Vec<Vec3>> {
    if !valid_ptr(array) {
        return None;
    }
    // One ReadProcessMemory for the whole array (BONE_COUNT * 0x20 bytes);
    // only the Vec3 position at +0x00 of each CTransform is used.
    let stride = BONE_STRIDE as usize;
    let mut raw = vec![0u8; stride * BONE_COUNT];
    if !process.read(array, &mut raw) {
        return None;
    }
    let mut bones = Vec::with_capacity(BONE_COUNT);
    for chunk in raw.chunks_exact(stride) {
        let v = Vec3::new(
            f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]),
            f32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]),
            f32::from_le_bytes([chunk[8], chunk[9], chunk[10], chunk[11]]),
        );
        if !v.finite() {
            return None;
        }
        bones.push(v);
    }
    bones_plausible(&bones, origin).then_some(bones)
}

struct CachedInfo {
    handle: u32,
    team: u8,
    name: String,
}

// Per-attach reader state: cached chunk pointers and slowly-changing
// controller info (name, team) so each snapshot needs far fewer syscalls.
struct Reader {
    process: Arc<Process>,
    client_base: u64,
    client_size: u64,
    bone_offset: Option<u64>,
    bone_arrays: HashMap<u64, u64>, // scene node -> bone array pointer
    entity_list: u64,
    chunk0: u64,
    extra_chunks: HashMap<u32, u64>,
    info: HashMap<i32, CachedInfo>,
    next_slow_refresh: Instant,
}

impl Reader {
    fn new(process: Arc<Process>, client_base: u64, client_size: u64) -> Reader {
        Reader {
            process,
            client_base,
            client_size,
            bone_offset: None,
            bone_arrays: HashMap::new(),
            entity_list: 0,
            chunk0: 0,
            extra_chunks: HashMap::new(),
            info: HashMap::new(),
            next_slow_refresh: Instant::now(),
        }
    }

    // Resolves an entity list index to its entity pointer. When expected_handle
    // is set, the identity's handle must match it, otherwise the slot was
    // reused for another entity and is rejected. One 0x18-byte read.
    fn resolve_identity(&mut self, index: i32, expected_handle: Option<u32>) -> Option<u64> {
        if index < 0 {
            return None;
        }
        let chunk_index = (index as u32) >> ENTITY_CHUNK_SHIFT;
        let chunk = if chunk_index == 0 {
            self.chunk0
        } else {
            match self.extra_chunks.get(&chunk_index) {
                Some(&c) => c,
                None => {
                    let c = self
                        .process
                        .read_u64(self.entity_list + ENTITY_LIST_CHUNKS + 8 * chunk_index as u64)?;
                    if !valid_ptr(c) {
                        return None;
                    }
                    self.extra_chunks.insert(chunk_index, c);
                    c
                }
            }
        };
        let index_in_chunk = (index as u64) & ((1u64 << ENTITY_CHUNK_SHIFT) - 1);
        let identity = chunk + ENTITY_CHUNK_STRIDE * index_in_chunk;

        let mut raw = [0u8; 0x18];
        if !self.process.read(identity, &mut raw) {
            return None;
        }
        let e = ENTITY_IDENTITY_TO_ENTITY as usize;
        let entity = u64::from_le_bytes(raw[e..e + 8].try_into().ok()?);
        if let Some(expected) = expected_handle {
            let h = IDENTITY_HANDLE as usize;
            let handle = u32::from_le_bytes(raw[h..h + 4].try_into().ok()?);
            if handle != expected {
                return None;
            }
        }
        valid_ptr(entity).then_some(entity)
    }

    fn read_bones(&mut self, scene_node: u64, origin: Vec3) -> Vec<Vec3> {
        if self.bone_arrays.len() > 128 {
            self.bone_arrays.clear();
        }
        // Fast path: cached array pointer for this scene node (saves the
        // pointer read; the plausibility check rejects stale pointers).
        if let Some(&array) = self.bone_arrays.get(&scene_node) {
            if let Some(bones) = read_bones_from(&self.process, array, origin) {
                return bones;
            }
            self.bone_arrays.remove(&scene_node);
        }
        if let Some(off) = self.bone_offset {
            if let Some(array) = self.process.read_u64(scene_node + off) {
                if let Some(bones) = read_bones_from(&self.process, array, origin) {
                    self.bone_arrays.insert(scene_node, array);
                    return bones;
                }
            }
            self.bone_offset = None;
        }
        for cand in BONE_ARRAY_CANDIDATES {
            if let Some(array) = self.process.read_u64(scene_node + cand) {
                if let Some(bones) = read_bones_from(&self.process, array, origin) {
                    self.bone_offset = Some(cand);
                    self.bone_arrays.insert(scene_node, array);
                    return bones;
                }
            }
        }
        Vec::new()
    }

    fn identity_info(&mut self, index: i32, controller: u64, handle: u32, refresh: bool) -> (u8, String) {
        if !refresh {
            if let Some(c) = self.info.get(&index) {
                if c.handle == handle {
                    return (c.team, c.name.clone());
                }
            }
        }
        let team = self.process.read_u8(controller + M_I_TEAM_NUM).unwrap_or(0);
        let name = read_player_name(&self.process, controller);
        self.info.insert(
            index,
            CachedInfo {
                handle,
                team,
                name: name.clone(),
            },
        );
        (team, name)
    }

    fn read_snapshot(&mut self, opts: &ReadOptions, snap: &mut Snapshot) {
        if self.client_base == 0 || self.client_size < 0x1000 {
            snap.status = "client.dll module range invalid".to_string();
            return;
        }

        let view = match read_view_matrix(&self.process, self.client_base + DW_VIEW_MATRIX) {
            Some(m) => m,
            None => {
                snap.status = "view matrix unreadable".to_string();
                return;
            }
        };
        snap.view_matrix = view;

        let entity_list = match self.process.read_u64(self.client_base + DW_ENTITY_LIST) {
            Some(v) if valid_ptr(v) => v,
            _ => {
                snap.status = "entity list unreadable (menu or loading?)".to_string();
                return;
            }
        };
        let local_controller = match self.process.read_u64(self.client_base + DW_LOCAL_PLAYER_CONTROLLER) {
            Some(v) if valid_ptr(v) => v,
            _ => {
                snap.status = "local player unreadable (menu or loading?)".to_string();
                return;
            }
        };
        self.entity_list = entity_list;

        // Chunk 0 holds entity indices 0..511, which includes the controller
        // slots 1..64. Re-read its pointer each snapshot (it can move when the
        // game grows the entity system); other chunks are cached.
        let chunk0 = match self.process.read_u64(entity_list + ENTITY_LIST_CHUNKS) {
            Some(c) if valid_ptr(c) => c,
            _ => {
                snap.status = "entity chunk unreadable".to_string();
                return;
            }
        };
        self.chunk0 = chunk0;

        // One read for all controller identity slots (index 1..=64).
        const SLOT_COUNT: usize = (PLAYER_INDEX_MAX - PLAYER_INDEX_MIN + 1) as usize;
        let mut slots = [0u8; SLOT_COUNT * ENTITY_CHUNK_STRIDE as usize];
        let slots_addr = chunk0 + ENTITY_CHUNK_STRIDE * PLAYER_INDEX_MIN as u64;
        if !self.process.read(slots_addr, &mut slots) {
            snap.status = "entity slots unreadable".to_string();
            return;
        }

        snap.local_team = self.process.read_u8(local_controller + M_I_TEAM_NUM).unwrap_or(0);

        let resolve_pawn = |reader: &mut Reader, controller: u64| -> Option<u64> {
            let handle = reader.process.read_u32(controller + M_H_PLAYER_PAWN)?;
            if handle == 0 || handle == INVALID_HANDLE {
                return None;
            }
            let index = (handle & HANDLE_INDEX_MASK) as i32;
            reader.resolve_identity(index, Some(handle))
        };

        if let Some(local_pawn) = resolve_pawn(self, local_controller) {
            if let Some(scene) = self.process.read_u64(local_pawn + M_P_GAME_SCENE_NODE) {
                if valid_ptr(scene) {
                    if let Some(origin) = self.process.read_vec3(scene + M_VEC_ABS_ORIGIN) {
                        snap.local_origin = origin;
                    }
                }
            }
        }

        let now = Instant::now();
        let slow_refresh = now >= self.next_slow_refresh;
        if slow_refresh {
            self.next_slow_refresh = now + Duration::from_secs(2);
        }
        let esp_enabled = opts.esp_enabled.load(Ordering::Relaxed);
        let show_teammates = opts.show_teammates.load(Ordering::Relaxed);
        let max_distance_units = opts.max_distance() / UNITS_TO_METERS;

        let mut players: Vec<Player> = Vec::with_capacity(16);
        for slot in 0..SLOT_COUNT {
            let base = slot * ENTITY_CHUNK_STRIDE as usize;
            let e = base + ENTITY_IDENTITY_TO_ENTITY as usize;
            let controller = u64::from_le_bytes(slots[e..e + 8].try_into().unwrap());
            if !valid_ptr(controller) || controller == local_controller {
                continue;
            }
            let h = base + IDENTITY_HANDLE as usize;
            let handle = u32::from_le_bytes(slots[h..h + 4].try_into().unwrap());
            let index = PLAYER_INDEX_MIN + slot as i32;

            let pawn = match resolve_pawn(self, controller) {
                Some(p) => p,
                None => continue,
            };

            // One read covers m_pGameSceneNode (0x330), m_iHealth (0x34C) and
            // m_lifeState (0x354).
            let block_len = (M_LIFE_STATE - M_P_GAME_SCENE_NODE + 1) as usize;
            let mut block = [0u8; 0x28];
            if block_len > block.len()
                || !self.process.read(pawn + M_P_GAME_SCENE_NODE, &mut block[..block_len])
            {
                continue;
            }
            let scene = u64::from_le_bytes(block[0..8].try_into().unwrap());
            if !valid_ptr(scene) {
                continue;
            }
            let h = (M_I_HEALTH - M_P_GAME_SCENE_NODE) as usize;
            let health = i32::from_le_bytes(block[h..h + 4].try_into().unwrap());
            let life_state = block[(M_LIFE_STATE - M_P_GAME_SCENE_NODE) as usize];
            if health <= 0 || life_state != 0 {
                continue;
            }

            // m_vecAbsOrigin (0xC8, 12 bytes) and m_bDormant (0x103) in one read.
            let mut scene_raw = [0u8; 0x3C];
            if !self.process.read(scene + M_VEC_ABS_ORIGIN, &mut scene_raw) {
                continue;
            }
            if scene_raw[(M_B_DORMANT - M_VEC_ABS_ORIGIN) as usize] != 0 {
                continue;
            }
            let origin = Vec3::new(
                f32::from_le_bytes(scene_raw[0..4].try_into().unwrap()),
                f32::from_le_bytes(scene_raw[4..8].try_into().unwrap()),
                f32::from_le_bytes(scene_raw[8..12].try_into().unwrap()),
            );
            if !origin.finite() {
                continue;
            }

            let (team, name) = self.identity_info(index, controller, handle, slow_refresh);
            let distance = origin.sub(snap.local_origin).length();
            let teammate = snap.local_team != 0 && team == snap.local_team;

            // Skeleton reads are the most expensive part; skip them when the
            // player cannot be drawn (behind camera, out of range, hidden team).
            let depth = origin.x * view[3][0] + origin.y * view[3][1] + origin.z * view[3][2] + view[3][3];
            let want_bones = esp_enabled
                && !(teammate && !show_teammates)
                && distance <= max_distance_units
                && depth > 0.0;
            let bones = if want_bones {
                self.read_bones(scene, origin)
            } else {
                Vec::new()
            };

            players.push(Player {
                name,
                origin,
                health,
                team,
                distance,
                bones,
            });
        }

        snap.players = players;
        snap.valid = true;
        snap.status = match snap.bone_offset {
            Some(off) => format!("ok  |  bones +0x{off:X}  |  {} players", snap.players.len()),
            None => format!("ok  |  skeleton: bone array not found  |  {} players", snap.players.len()),
        };
    }
}
