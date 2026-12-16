use std::collections::HashMap;
use std::ffi::c_void;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, Process32FirstW, Process32NextW,
    MODULEENTRY32W, PROCESSENTRY32W, TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
};

struct ModuleInfo {
    base: u64,
    size: u64,
}

// External read-only view of the game process. Only PROCESS_VM_READ and
// PROCESS_QUERY_LIMITED_INFORMATION are requested; no injection, no hooks.
pub struct Process {
    handle: HANDLE,
    pid: u32,
    modules: HashMap<String, ModuleInfo>,
}

// HANDLE is just a kernel handle value; ReadProcessMemory/GetExitCodeProcess
// are thread-safe on it.
unsafe impl Send for Process {}

impl Drop for Process {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

impl Process {
    pub fn attach(exe_name: &str) -> Option<Process> {
        let target = exe_name.to_ascii_lowercase();
        let pid = find_pid(&target)?;

        let handle = unsafe {
            OpenProcess(
                PROCESS_VM_READ | PROCESS_QUERY_LIMITED_INFORMATION,
                false,
                pid,
            )
        }
        .ok()?;

        let mut process = Process {
            handle,
            pid,
            modules: HashMap::new(),
        };
        process.refresh_modules();
        Some(process)
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn module(&self, name: &str) -> Option<(u64, u64)> {
        self.modules
            .get(&name.to_ascii_lowercase())
            .map(|m| (m.base, m.size))
    }

    pub fn alive(&self) -> bool {
        let mut code: u32 = 0;
        let ok = unsafe { GetExitCodeProcess(self.handle, &mut code) }.is_ok();
        ok && code == 259 // STILL_ACTIVE
    }

    fn refresh_modules(&mut self) {
        self.modules.clear();
        let snapshot = match unsafe {
            CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, self.pid)
        } {
            Ok(s) => s,
            Err(_) => return,
        };

        let mut entry = MODULEENTRY32W {
            dwSize: std::mem::size_of::<MODULEENTRY32W>() as u32,
            ..Default::default()
        };
        unsafe {
            if Module32FirstW(snapshot, &mut entry).is_ok() {
                loop {
                    let name = wide_to_string(&entry.szModule);
                    self.modules.insert(
                        name.to_ascii_lowercase(),
                        ModuleInfo {
                            base: entry.modBaseAddr as usize as u64,
                            size: entry.modBaseSize as u64,
                        },
                    );
                    if Module32NextW(snapshot, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snapshot);
        }
    }

    // Fails unless every requested byte was read.
    pub fn read(&self, address: u64, buffer: &mut [u8]) -> bool {
        if address == 0 || buffer.is_empty() {
            return false;
        }
        let mut read: usize = 0;
        let ok = unsafe {
            ReadProcessMemory(
                self.handle,
                address as usize as *const c_void,
                buffer.as_mut_ptr() as *mut c_void,
                buffer.len(),
                Some(&mut read),
            )
        }
        .is_ok();
        ok && read == buffer.len()
    }

    pub fn read_u8(&self, address: u64) -> Option<u8> {
        let mut b = [0u8; 1];
        self.read(address, &mut b).then_some(b[0])
    }

    pub fn read_u32(&self, address: u64) -> Option<u32> {
        let mut b = [0u8; 4];
        self.read(address, &mut b).then(|| u32::from_le_bytes(b))
    }

    pub fn read_u64(&self, address: u64) -> Option<u64> {
        let mut b = [0u8; 8];
        self.read(address, &mut b).then(|| u64::from_le_bytes(b))
    }

    pub fn read_vec3(&self, address: u64) -> Option<crate::math::Vec3> {
        let mut b = [0u8; 12];
        if !self.read(address, &mut b) {
            return None;
        }
        let v = crate::math::Vec3::new(
            f32::from_le_bytes(b[0..4].try_into().ok()?),
            f32::from_le_bytes(b[4..8].try_into().ok()?),
            f32::from_le_bytes(b[8..12].try_into().ok()?),
        );
        v.finite().then_some(v)
    }
}

fn wide_to_string(wide: &[u16]) -> String {
    let len = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..len])
}

fn find_pid(target_lower: &str) -> Option<u32> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.ok()?;
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut found = None;
    unsafe {
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                if wide_to_string(&entry.szExeFile).to_ascii_lowercase() == target_lower {
                    found = Some(entry.th32ProcessID);
                    break;
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
    found
}
