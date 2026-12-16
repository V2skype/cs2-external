# cs2 external esp (Rust)

Fully external CS2 ESP: `ReadProcessMemory` only, no injection, no hooks. A
transparent topmost D3D11 overlay window follows the CS2 client rect and draws
the ESP with a custom single-draw-call renderer (no ImGui, no per-frame window
enumeration, V-Sync'd frame loop, memory reads on a dedicated thread).

This is the Rust rewrite of `cs2-external-esp/` (C++). The C++ project is
untouched.

## Build

Requirements: Windows 11 x64, Rust stable (MSVC toolchain, `x86_64-pc-windows-msvc`),
internet access on first build (crates: `windows 0.52`, `ab_glyph 0.2`).

```
cd cs2-esp-rs
cargo build --release
```

Output: `cs2-esp-rs/target/release/cs2_esp_rs.exe`. Run it while CS2 is running
(admin only if CS2 runs elevated). Use windowed or borderless fullscreen;
exclusive fullscreen will not show the overlay. The text atlas is built at
startup from `C:\Windows\Fonts\segoeui.ttf` (fallbacks: arial, tahoma, consola).

## Controls

| Key / control | Action |
| --- | --- |
| `Insert` | show / hide the menu (starts hidden; the overlay is always click-through). |
| `End` | save settings and exit |
| Menu "Save & exit" | save settings and exit |
| Menu "Reset defaults" | reset all settings to defaults |
| Drag the title bar | move the menu |

Settings are stored in `cs2-esp.ini` next to the exe and loaded on start.

## Customization

- ESP elements: box style (Off / Full / Corner), box fill + opacity, corner arm
  length, skeleton (Off / Lines / Joints), snaplines (Off / Bottom / Top / Crosshair),
  head circle, health bar, name, distance, show teammates, max distance.
- Line thickness, text scale, enemy color and team color (RGB sliders), swatches
  shown in the Colors section header.
- Performance: memory read rate (30-300 Hz), frame cap (V-Sync / 60 / 120 / 144 / 240).
  Default is V-Sync and 240 Hz reads (matches a 240 Hz display so player
  positions update every frame; lower it to 120 if you want fewer reads).

## Why it is smoother than the old version

- **Overlay presentation**: the overlay is a DirectComposition flip-model swap
  chain (`DXGI_SWAP_EFFECT_FLIP_DISCARD`, `DXGI_ALPHA_MODE_PREMULTIPLIED`,
  `SetMaximumFrameLatency(1)`) on a `WS_EX_NOREDIRECTIONBITMAP` window. DWM
  composites it on the GPU with true per-pixel alpha; there is no full-window
  bitmap copy per frame like the old layered color-key window had. If
  DirectComposition cannot be created, it falls back to the layered color-key
  window (`CS2_ESP_LAYERED=1` forces the fallback for testing). The preview
  status line shows which path is active (`dcomp` / `layered`).
- **Fresh view matrix every frame**: the render thread reads `dwViewMatrix`
  itself right before projecting (one 64-byte read through the shared process
  handle). Camera rotation is therefore never stale, which is what made boxes
  trail behind during fast turns. Player positions/bones still come from the
  reader thread snapshot.
- **Far fewer memory reads**: one `ReadProcessMemory` fetches all 64 controller
  identity slots (7 KB), one 40-byte read gets scene node pointer + health +
  lifeState, one 60-byte read gets origin + dormant, one read gets the whole
  bone array (its pointer is cached per scene node). Names and teams are cached
  per controller slot and refreshed every 2 s. Skeleton reads are skipped for
  players behind the camera, beyond max distance, hidden teammates, or when ESP
  is disabled. Chunk pointers are cached per attach. This cuts the reader from
  ~350-450 syscalls per snapshot to roughly 4-6 per visible player, so the
  reader stops contending with CS2 when its frame time spikes (smokes, heavy
  scenes).
- **Priority**: the render thread runs at Above Normal so its V-Sync wake-up
  is never delayed past a refresh (a missed vblank at 240 Hz is a visible
  hitch); the reader thread runs at Below Normal, so the heavy memory reading
  never takes CPU time away from the game. Reader frame waits spin for at most
  ~120 us (previously ~450 us), so the reader stops burning a core.
- **Frame pacing**: `Present(1, 0)` (V-Sync) blocks for the display refresh, or
  a sleep-paced cap (60/120/144/240). The game window handle is cached and
  `EnumWindows` only runs when the cached handle is gone or every 1.5 s.
- **Rendering**: one dynamic vertex buffer, one `Draw` call per frame, one R8
  glyph atlas texture, no ImGui.
- **Input**: the overlay window is created `WS_EX_LAYERED | WS_EX_TRANSPARENT`
  and never changes its style, so Windows excludes it from hit-testing for every
  process and the game always receives clicks. While the menu is open, a
  separate small layered window (the menu blocker) sits over the panel only,
  absorbs menu clicks, and never activates; closing the menu hides it. The
  overlay and blocker are hidden whenever CS2 is not the foreground window, so
  nothing can be clicked or covered outside the game.

## Offsets

All offsets are in `src/config.rs`. Source of the dump:
https://github.com/sezzyaep/CS2-OFFSETS (main branch), ExitScam dumper, build
14201, generated 2026-11-23, fetched 2026-12-16. Client-relative unless noted.

| Config constant | Source field | Value |
| --- | --- | --- |
| `DW_ENTITY_LIST` | `offsets.json` client.dll `dwEntityList` | 0x27145B0 |
| `DW_LOCAL_PLAYER_CONTROLLER` | `offsets.json` client.dll `dwLocalPlayerController` | 0x2536300 |
| `DW_VIEW_MATRIX` | `offsets.json` client.dll `dwViewMatrix` | 0x25643D0 |
| `M_H_PLAYER_PAWN` | `CCSPlayerController::m_hPlayerPawn` | 0x92C |
| `M_I_TEAM_NUM` | `C_BaseEntity::m_iTeamNum` (uint8) | 0x3E7 |
| `M_ISZ_PLAYER_NAME` | `CBasePlayerController::m_iszPlayerName` (char[128]) | 0x6FC |
| `M_I_HEALTH` | `C_BaseEntity::m_iHealth` (int32) | 0x34C |
| `M_LIFE_STATE` | `C_BaseEntity::m_lifeState` (uint8) | 0x354 |
| `M_P_GAME_SCENE_NODE` | `C_BaseEntity::m_pGameSceneNode` | 0x330 |
| `M_VEC_ABS_ORIGIN` | `CGameSceneNode::m_vecAbsOrigin` (VectorWS) | 0xC8 |
| `M_B_DORMANT` | `CGameSceneNode::m_bDormant` (bool) | 0x103 |

Entity list layout (not in that repo; verified live on build 14184 by
scros22/cs2-universal-offsets, same as the C++ build that was confirmed working):

- `ENTITY_LIST_CHUNKS = 0x10`, `ENTITY_CHUNK_SHIFT = 9`, `HANDLE_INDEX_MASK = 0x7FFF`.
- `ENTITY_CHUNK_STRIDE = 0x70` (`sizeof(CEntityIdentity)` on builds 14175+; `0x78`
  on older builds).
- `ENTITY_IDENTITY_TO_ENTITY = 0x0`, `IDENTITY_HANDLE = 0x10` (rejects reused slots).

```
chunk    = read(entityList + 0x10 + 8 * (index >> 9))
identity = chunk + 0x70 * (index & 0x1FF)
entity   = read(identity + 0x0)         // handle check at identity + 0x10 for pawns
```

### Skeleton

- `CSkeletonInstance::m_modelState = 0x140` (schema field; `CSkeletonInstance`
  inherits `CGameSceneNode`).
- The bone array pointer sits inside `CModelState` at `+0x80`, i.e. scene node
  `+0x1C0`; that pointer is **not** in the schema dump. It is detected at runtime:
  `BONE_ARRAY_CANDIDATES = [0x1C0, 0x1D0]` are probed against the local pawn and
  each candidate is only accepted when the resulting skeleton is plausible
  (pelvis 8-60 units above the feet, head 30-90 units above, both within 48 units
  horizontally). The chosen offset is shown in the menu status line, e.g.
  `ok  |  bones +0x1C0  |  10 players`. If no candidate validates the status says
  `skeleton: bone array not found` and the box falls back to the fixed 72-unit
  height. If CS2 updates and the skeleton disappears, re-check this in ReClass:
  scene node `+0x1C0` should point to an array of `CTransform` (`0x20` bytes:
  `VectorAligned m_vPosition` at `+0x00`, quaternion at `+0x10`).
- Bone stride `0x20`, bone count `23`.
- Bone indices (stock CS2 player skeleton, verified live on build 14184 by
  scros22/cs2-universal-offsets; same layout in IMXNOOBX/cs2-external-esp):
  1 pelvis, 2-5 spine_0..3, 6 neck, 7 head, 8-11 left arm (clavicle, upper, lower,
  hand), 12-15 right arm, 17-19 left leg (upper, lower, ankle), 20-22 right leg.
  Bone 0 is the root. Connections are in `BONE_PAIRS`.

## Preview mode (no CS2 needed)

```
CS2_ESP_PREVIEW=1 cs2_esp_rs.exe
```

Renders three fabricated players at a fixed 1280x720 overlay at (100, 100) with a
view matrix that matches the preview positions. Useful to check the menu, fonts
and every ESP style before starting the game. No memory is read in this mode.

## Notes and limits

- Reads are validated: partial reads fail, null/out-of-range pointers are skipped,
  non-finite positions are dropped, dormant entities are skipped. The process
  handle is dropped when CS2 exits and re-opened every second until it returns.
- Transparency: DirectComposition with premultiplied alpha gives smooth
  anti-aliased edges and translucent menu/ESP fills. The layered fallback uses
  the old color-key technique (hard edges, opaque menu).
- Device loss (driver reset, fullscreen mode switch) drops the D3D11 objects and
  rebuilds them on the next frame in the same presentation mode.
- The ESP cannot be smoother than the display refresh. On a 240 Hz display keep
  Frame cap on `Sync` (default) and Read rate at 240 Hz so positions update on
  every frame; at 60 Hz a fast turn still shows up to one refresh interval of
  movement.
- No aim, no triggerbot, no visibility check. ESP only.
- Distance uses 1 game unit ~ 1 inch (`0.0254 m`) and is approximate.
- Box top uses head bone + 6 units when the skeleton is available, otherwise
  feet + 72 units.
- The menu is closed at start. Press `Insert` to open it: while open, the panel
  area captures the mouse so its controls work and clicks do not reach the game;
  the rest of the overlay remains click-through, and closing the menu makes the
  whole overlay click-through again. Drag the title bar to move the panel.

## Checks to run first

1. `cargo build --release` (must finish without warnings).
2. `CS2_ESP_PREVIEW=1 target\release\cs2_esp_rs.exe` and look at the overlay:
   boxes, skeleton, health bars, names, distances, menu. The status line should
   read `preview mode | dcomp` (or `layered` if the fallback was used).
3. Start CS2 (borderless / windowed), run `target\release\cs2_esp_rs.exe`, press
   `Insert`: status should show `ok | bones +0x... | N players`; if it shows
   `waiting for cs2.exe` / `client.dll` or `entity list unreadable`, the game is
   in a menu/loading state or the offsets are stale for the current build.
