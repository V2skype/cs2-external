// Build-dependent values for CS2. Everything here is relative to client.dll
// unless stated otherwise.
//
// Offset source: https://github.com/sezzyaep/CS2-OFFSETS (main branch),
// ExitScam dumper, build 14201, generated 2026-11-23, fetched 2026-12-16.
// Globals from offsets.json; schema fields from client_dll.hpp.
// Re-dump after every CS2 update.

pub const TARGET_PROCESS: &str = "cs2.exe";
pub const CLIENT_MODULE: &str = "client.dll";

// --- client.dll globals (offsets.json) ---
pub const DW_ENTITY_LIST: u64 = 0x27145B0; // CGameEntitySystem*
pub const DW_LOCAL_PLAYER_CONTROLLER: u64 = 0x2536300; // CCSPlayerController*
pub const DW_VIEW_MATRIX: u64 = 0x25643D0; // float[4][4], row-major

// --- CGameEntitySystem chunked entity list ---
// chunk    = read(entityList + ENTITY_LIST_CHUNKS + 8 * (index >> ENTITY_CHUNK_SHIFT))
// identity = chunk + ENTITY_CHUNK_STRIDE * (index & ((1 << ENTITY_CHUNK_SHIFT) - 1))
// entity   = read(identity + ENTITY_IDENTITY_TO_ENTITY)
//
// ENTITY_CHUNK_STRIDE is sizeof(CEntityIdentity): 0x70 on builds 14175+,
// 0x78 on older builds. Not published by the schema dumper; verified live on
// build 14184 by scros22/cs2-universal-offsets.
pub const ENTITY_LIST_CHUNKS: u64 = 0x10;
pub const ENTITY_CHUNK_SHIFT: u32 = 9;
pub const ENTITY_CHUNK_STRIDE: u64 = 0x70;
pub const ENTITY_IDENTITY_TO_ENTITY: u64 = 0x0; // CEntityIdentity::m_pEntity
pub const IDENTITY_HANDLE: u64 = 0x10; // CEntityIdentity handle (slot reuse check)
pub const HANDLE_INDEX_MASK: u32 = 0x7FFF;

// --- Schema offsets (client_dll.hpp) ---
// CCSPlayerController -> CBasePlayerController
pub const M_H_PLAYER_PAWN: u64 = 0x92C; // CCSPlayerController::m_hPlayerPawn, CHandle<C_CSPlayerPawn>
pub const M_ISZ_PLAYER_NAME: u64 = 0x6FC; // CBasePlayerController::m_iszPlayerName, char[128]
// C_BaseEntity
pub const M_I_TEAM_NUM: u64 = 0x3E7; // uint8
pub const M_I_HEALTH: u64 = 0x34C; // int32
pub const M_LIFE_STATE: u64 = 0x354; // uint8, 0 = alive
pub const M_P_GAME_SCENE_NODE: u64 = 0x330; // CGameSceneNode* (CSkeletonInstance on pawns)
// CGameSceneNode
pub const M_VEC_ABS_ORIGIN: u64 = 0xC8; // VectorWS, feet position
pub const M_B_DORMANT: u64 = 0x103; // bool, true while outside local PVS

// --- Skeleton (CSkeletonInstance : CGameSceneNode) ---
// m_modelState is schema field CSkeletonInstance::m_modelState = 0x140.
// The world-space bone array pointer lives inside CModelState at +0x80, which
// is not a schema field; it is detected at runtime by probing the candidates
// below against the local pawn (see game.rs::probe_bone_array). Reported
// scene_node-relative values: 0x1C0 (builds ~14174+), 0x1D0 (older).
pub const BONE_ARRAY_CANDIDATES: [u64; 2] = [0x1C0, 0x1D0];
pub const BONE_STRIDE: u64 = 0x20; // CTransform: VectorAligned m_vPosition @0x00, Quaternion @0x10
pub const BONE_COUNT: usize = 23; // highest used bone index + 1

// Bone indices for the stock CS2 player skeleton (verified live on build 14184
// by scros22/cs2-universal-offsets; same layout in community skeleton ESPs):
// 1 pelvis, 2-5 spine_0..3, 6 neck_0, 7 head_0, 8-11 left arm (clavicle, upper,
// lower, hand), 12-15 right arm, 17-19 left leg (upper, lower, ankle),
// 20-22 right leg. Bone 0 is the root/feet anchor.
pub const BONE_PAIRS: [(usize, usize); 20] = [
    (1, 2),
    (2, 3),
    (3, 4),
    (4, 5),
    (5, 6),
    (6, 7),
    (6, 8),
    (8, 9),
    (9, 10),
    (10, 11),
    (6, 12),
    (12, 13),
    (13, 14),
    (14, 15),
    (1, 17),
    (17, 18),
    (18, 19),
    (1, 20),
    (20, 21),
    (21, 22),
];

// --- Game constants (not offsets) ---
pub const PLAYER_INDEX_MIN: i32 = 1;
pub const PLAYER_INDEX_MAX: i32 = 64;
pub const INVALID_HANDLE: u32 = 0xFFFF_FFFF;
pub const MAX_NAME_BYTES: usize = 32;
pub const PLAYER_HEIGHT: f32 = 72.0; // standing height in game units
pub const HEAD_BONE_TOP_OFFSET: f32 = 6.0; // above head_0 bone, approximate top of skull
pub const UNITS_TO_METERS: f32 = 0.0254; // 1 game unit ~ 1 inch, approximate
