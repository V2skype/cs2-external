#![windows_subsystem = "windows"]

mod config;
mod esp;
mod font;
mod game;
mod gfx;
mod math;
mod memory;
mod menu;
mod settings;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VIRTUAL_KEY, VK_END, VK_INSERT, VK_LBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClientRect, GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId, IsIconic,
    IsWindow, IsWindowVisible, MessageBoxW, MB_ICONERROR,
};

use game::{Player, ProcessLink, ReadOptions, Snapshot};
use gfx::Overlay;
use math::{Vec2, Vec3};
use menu::{Menu, Mouse};
use settings::{settings_path, Settings};

fn key_down(vk: VIRTUAL_KEY) -> bool {
    (unsafe { GetAsyncKeyState(vk.0 as i32) } as u16 & 0x8000) != 0
}

struct WindowSearch {
    pid: u32,
    best: HWND,
    best_area: i64,
}

unsafe extern "system" fn enum_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let search = &mut *(lparam.0 as *mut WindowSearch);
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid != search.pid || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return BOOL(1);
    }
    let mut rect = RECT::default();
    if GetClientRect(hwnd, &mut rect).is_err() {
        return BOOL(1);
    }
    let area = (rect.right - rect.left) as i64 * (rect.bottom - rect.top) as i64;
    if area > search.best_area {
        search.best_area = area;
        search.best = hwnd;
    }
    BOOL(1)
}

// Picks the largest visible window owned by the game process.
fn find_game_window(pid: u32) -> Option<HWND> {
    let mut search = WindowSearch {
        pid,
        best: HWND(0),
        best_area: 0,
    };
    unsafe {
        let _ = EnumWindows(
            Some(enum_window_proc),
            LPARAM(&mut search as *mut WindowSearch as isize),
        );
    }
    if search.best.0 != 0 && search.best_area > 0 {
        Some(search.best)
    } else {
        None
    }
}

// Client area of the game window in screen pixels.
fn client_rect_screen(hwnd: HWND) -> Option<(i32, i32, i32, i32)> {
    unsafe {
        let mut rect = RECT::default();
        GetClientRect(hwnd, &mut rect).ok()?;
        let mut origin = POINT::default();
        if !ClientToScreen(hwnd, &mut origin).as_bool() {
            return None;
        }
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w <= 0 || h <= 0 {
            return None;
        }
        Some((origin.x, origin.y, w, h))
    }
}

// True while the foreground window belongs to the game process: the overlay is
// only shown over CS2 itself and hides when the user alt-tabs to anything else.
fn game_in_foreground(pid: u32) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0 == 0 {
            return false;
        }
        let mut fg_pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut fg_pid));
        fg_pid == pid
    }
}

fn show_error(text: &str) {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let caption: Vec<u16> = "cs2 esp".encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        MessageBoxW(
            HWND(0),
            PCWSTR(wide.as_ptr()),
            PCWSTR(caption.as_ptr()),
            MB_ICONERROR,
        );
    }
}

// UI preview without CS2: CS2_ESP_PREVIEW=1 draws fabricated players so the
// overlay, ESP styles and menu can be checked while the game is closed.
fn preview_snapshot() -> Snapshot {
    let mut view = [[0f32; 4]; 4];
    view[0] = [0.0, -1.0, 0.0, 0.0]; // clip x = -world y
    view[1] = [0.0, 0.0, 1.0, 0.0]; // clip y = world z
    view[3] = [1.0, 0.0, 0.0, 0.0]; // clip w = world x (forward)

    // Bone positions above the feet (dy, dz) for the stock skeleton layout.
    let layout: [(usize, f32, f32); 23] = [
        (0, 0.0, 0.0),
        (1, 0.0, 36.0),
        (2, 0.0, 40.0),
        (3, 0.0, 44.0),
        (4, 0.0, 48.0),
        (5, 0.0, 52.0),
        (6, 0.0, 56.0),
        (7, 0.0, 63.0),
        (8, -7.0, 53.0),
        (9, -9.0, 48.0),
        (10, -11.0, 36.0),
        (11, -12.0, 30.0),
        (12, 7.0, 53.0),
        (13, 9.0, 48.0),
        (14, 11.0, 36.0),
        (15, 12.0, 30.0),
        (16, 0.0, 0.0),
        (17, -5.0, 34.0),
        (18, -6.0, 18.0),
        (19, -6.0, 2.0),
        (20, 5.0, 34.0),
        (21, 6.0, 18.0),
        (22, 6.0, 2.0),
    ];

    let make = |wx: f32, wy: f32, health: i32, team: u8, name: &str| -> Player {
        let origin = Vec3::new(wx, wy, -36.0);
        let mut bones = vec![Vec3::default(); layout.len()];
        for (idx, dy, dz) in layout {
            bones[idx] = Vec3::new(origin.x, origin.y + dy, origin.z + dz);
        }
        Player {
            name: name.to_string(),
            origin,
            health,
            team,
            distance: origin.length(),
            bones,
        }
    };

    Snapshot {
        valid: true,
        status: "preview mode (CS2_ESP_PREVIEW=1)".to_string(),
        pid: 0,
        local_team: 3,
        local_origin: Vec3::default(),
        view_matrix: view,
        players: vec![
            make(300.0, 110.0, 100, 2, "enemy_one"),
            make(330.0, 0.0, 62, 2, "enemy_two"),
            make(280.0, -105.0, 24, 3, "teammate"),
        ],
        bone_offset: None,
    }
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // 1 ms timer resolution so the reader/frame pacing sleeps are not
        // rounded up to the default ~15.6 ms system tick.
        let _ = timeBeginPeriod(1);
        // Render thread slightly above normal so a 240 Hz wake-up is not
        // delayed by background work; the reader thread stays below normal.
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    }

    let preview = std::env::var_os("CS2_ESP_PREVIEW").is_some();

    let ini_path = settings_path();
    let mut settings = Settings::load(&ini_path);

    // Reader thread: owns the process handle and publishes snapshots.
    let shared: Arc<Mutex<Snapshot>> = Arc::new(Mutex::new(Snapshot::default()));
    let stop = Arc::new(AtomicBool::new(false));
    let read_hz = Arc::new(AtomicU32::new(settings.read_hz));
    let link = Arc::new(ProcessLink::new());
    let read_opts = Arc::new(ReadOptions::new());
    let reader = game::spawn_reader(
        shared.clone(),
        stop.clone(),
        read_hz.clone(),
        link.clone(),
        read_opts.clone(),
    );

    let mut overlay = match Overlay::new() {
        Ok(o) => o,
        Err(e) => {
            show_error(&format!("Failed to create overlay:\n{e}"));
            stop.store(true, Ordering::Relaxed);
            let _ = reader.join();
            return;
        }
    };

    let mut menu = Menu::new();
    let mut game_hwnd: Option<HWND> = None;
    let mut last_window_scan = Instant::now() - Duration::from_secs(5);
    let mut insert_prev = false;
    let mut end_prev = false;
    let mut mouse_prev_down = false;
    let mut next_frame = Instant::now();
    let mut quit = false;

    while !quit && overlay.pump() {
        // Hotkeys: Insert toggles the menu, End exits and saves.
        let insert_down = key_down(VK_INSERT);
        if insert_down && !insert_prev {
            menu.open = !menu.open;
        }
        insert_prev = insert_down;

        let end_down = key_down(VK_END);
        if end_down && !end_prev {
            quit = true;
        }
        end_prev = end_down;

        read_hz.store(settings.read_hz, Ordering::Relaxed);
        read_opts.esp_enabled.store(settings.esp_enabled, Ordering::Relaxed);
        read_opts.show_teammates.store(settings.show_teammates, Ordering::Relaxed);
        read_opts.set_max_distance(settings.max_distance);

        let (pid, snap_status) = if preview {
            (0u32, format!("preview mode  |  {}", overlay.mode_label()))
        } else {
            let guard = shared.lock().unwrap();
            (guard.pid, guard.status.clone())
        };

        // Track the game window. EnumWindows only runs when the cached handle
        // is gone or every 1.5 s; per-frame work is just GetClientRect + ClientToScreen.
        let mut show_overlay = false;
        if preview {
            overlay.set_rect(100, 100, 1280, 720);
            show_overlay = true;
        } else if pid == 0 {
            game_hwnd = None;
        } else {
            let cached_valid = game_hwnd.map(|h| unsafe { IsWindow(h).as_bool() }).unwrap_or(false);
            if !cached_valid || last_window_scan.elapsed() >= Duration::from_millis(1500) {
                last_window_scan = Instant::now();
                if let Some(found) = find_game_window(pid) {
                    game_hwnd = Some(found);
                } else if !cached_valid {
                    game_hwnd = None;
                }
            }
            if let Some(h) = game_hwnd {
                let iconic = unsafe { IsIconic(h).as_bool() };
                // Only draw while CS2 owns the foreground: alt-tabbed to the
                // desktop or another app, the overlay hides so it never shows
                // over, or blocks clicks on, anything outside the game.
                if !iconic && game_in_foreground(pid) {
                    if let Some((x, y, w, hh)) = client_rect_screen(h) {
                        overlay.set_rect(x, y, w, hh);
                        show_overlay = true;
                    }
                }
            }
        }
        overlay.set_visible(show_overlay);

        // Mouse position in overlay-window pixels.
        let mut mouse = Mouse::default();
        if show_overlay {
            let mut pt = POINT::default();
            let mut origin = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
                let _ = ClientToScreen(overlay.hwnd(), &mut origin);
            }
            mouse.pos = Vec2::new((pt.x - origin.x) as f32, (pt.y - origin.y) as f32);
            if menu.open {
                let down = key_down(VK_LBUTTON);
                mouse.down = down;
                mouse.pressed = down && !mouse_prev_down;
                mouse_prev_down = down;
            } else {
                mouse_prev_down = false;
            }
        } else {
            mouse_prev_down = false;
        }
        // The overlay itself is permanently click-through. The open menu panel
        // gets a small separate window over it that absorbs clicks, so clicks
        // inside the menu never fire the weapon and clicks anywhere else pass
        // straight to the game.
        if menu.open && show_overlay {
            let (ox, oy) = overlay.origin();
            let (mx, my, mw, mh) = menu.bounds();
            overlay.set_menu_capture(
                true,
                ox + mx.floor() as i32,
                oy + my.floor() as i32,
                mw.ceil() as i32,
                mh.ceil() as i32,
            );
        } else {
            overlay.set_menu_capture(false, 0, 0, 0, 0);
        }

        if show_overlay && overlay.begin_frame() {
            let guard = if preview { None } else { Some(shared.lock().unwrap()) };
            let preview_snap = if preview { Some(preview_snapshot()) } else { None };
            let snap: &Snapshot = match (&guard, &preview_snap) {
                (Some(g), _) => g,
                (_, Some(p)) => p,
                _ => unreachable!(),
            };
            if settings.esp_enabled {
                // Fresh view matrix right before drawing: no camera-rotation
                // staleness from the snapshot interval.
                let view = link.view_matrix().unwrap_or(snap.view_matrix);
                esp::draw_esp(&mut overlay, snap, &settings, &view);
            }
            drop(guard);

            if menu.open {
                let status = match &overlay.gpu_error {
                    Some(e) => format!("gpu: {e}"),
                    None => snap_status,
                };
                menu.draw(&mut overlay, &mut settings, &mouse, &status);
            }
            overlay.end_frame(settings.fps_cap == 0);
        }

        if menu.reset_requested {
            menu.reset_requested = false;
            settings = Settings::default();
            read_hz.store(settings.read_hz, Ordering::Relaxed);
        }
        if menu.exit_requested {
            quit = true;
        }

        // Frame pacing. With V-Sync (fps_cap == 0) Present(1, 0) blocks for us;
        // otherwise sleep until the next frame deadline. Hidden overlay: idle.
        if !show_overlay {
            std::thread::sleep(Duration::from_millis(16));
            next_frame = Instant::now();
        } else if settings.fps_cap == 0 {
            next_frame = Instant::now();
        } else {
            let frame = Duration::from_secs_f32(1.0 / settings.fps_cap as f32);
            next_frame += frame;
            let now = Instant::now();
            if next_frame > now {
                game::wait_until(next_frame);
            } else if now - next_frame > Duration::from_millis(100) {
                next_frame = now;
            }
        }
    }

    settings.save(&ini_path);
    stop.store(true, Ordering::Relaxed);
    let _ = reader.join();
    drop(overlay);
    unsafe {
        let _ = timeEndPeriod(1);
    }
}
