//! Small safe wrappers over the Win32 calls the launcher needs: registry values, memory status,
//! the local time, the process list, waiting on a process, a message box and the parent console.
use std::ffi::c_void;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

// ---------------------------------------------------------------- registry

/// A registry value under HKEY_LOCAL_MACHINE, as read.
#[derive(Debug, Clone, PartialEq)]
pub enum RegValue {
    Dword(u32),
    Qword(u64),
    Text(String),
    Multi(Vec<String>),
    Binary(Vec<u8>),
}

impl RegValue {
    /// A number from a DWORD, QWORD or little-endian binary value (the driver writes
    /// `HardwareInformation.qwMemorySize` as either).
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            RegValue::Dword(v) => Some(*v as u64),
            RegValue::Qword(v) => Some(*v),
            RegValue::Binary(b) if b.len() >= 8 => Some(u64::from_le_bytes(b[..8].try_into().ok()?)),
            RegValue::Binary(b) if b.len() >= 4 => Some(u32::from_le_bytes(b[..4].try_into().ok()?) as u64),
            RegValue::Text(t) => t.trim().parse().ok(),
            _ => None,
        }
    }
    pub fn as_text(&self) -> Option<String> {
        match self {
            RegValue::Text(t) => Some(t.clone()),
            RegValue::Multi(v) => Some(v.join("; ")),
            RegValue::Binary(b) => {
                // REG_BINARY descriptions are UTF-16 (some drivers write the adapter name so)
                let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                Some(from_wide(&w))
            }
            RegValue::Dword(v) => Some(v.to_string()),
            RegValue::Qword(v) => Some(v.to_string()),
        }
    }
}

pub fn reg_value(subkey: &str, name: &str) -> Option<RegValue> {
    reg_value_in(HKEY_LOCAL_MACHINE, subkey, name)
}

/// A text value under HKEY_CURRENT_USER.
pub fn reg_text_user(subkey: &str, name: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;
    reg_value_in(HKEY_CURRENT_USER, subkey, name).and_then(|v| v.as_text()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn reg_value_in(root: HKEY, subkey: &str, name: &str) -> Option<RegValue> {
    let sk = wide(subkey);
    let nm = wide(name);
    let mut ty = 0u32;
    let mut size = 0u32;
    // SAFETY: NUL-terminated wide strings; a null data pointer asks for the size.
    let rc = unsafe { RegGetValueW(root, sk.as_ptr(), nm.as_ptr(), 0x0000_ffff | 0x1000_0000, &mut ty, std::ptr::null_mut(), &mut size) };
    if rc != 0 || size == 0 {
        return None;
    }
    let mut buf = vec![0u8; size as usize + 8];
    let mut size2 = buf.len() as u32;
    // SAFETY: `buf` holds `size2` bytes.
    let rc = unsafe { RegGetValueW(root, sk.as_ptr(), nm.as_ptr(), 0x0000_ffff | 0x1000_0000, &mut ty, buf.as_mut_ptr() as *mut c_void, &mut size2) };
    if rc != 0 {
        return None;
    }
    buf.truncate(size2 as usize);
    let words = || -> Vec<u16> { buf.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect() };
    Some(match ty {
        4 if buf.len() >= 4 => RegValue::Dword(u32::from_le_bytes(buf[..4].try_into().ok()?)),
        11 if buf.len() >= 8 => RegValue::Qword(u64::from_le_bytes(buf[..8].try_into().ok()?)),
        1 | 2 => RegValue::Text(from_wide(&words())),
        7 => RegValue::Multi(words().split(|&c| c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()),
        _ => RegValue::Binary(buf),
    })
}

pub fn reg_text(subkey: &str, name: &str) -> Option<String> {
    reg_value(subkey, name).and_then(|v| v.as_text()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub fn reg_u64(subkey: &str, name: &str) -> Option<u64> {
    reg_value(subkey, name).and_then(|v| v.as_u64())
}

/// The names of the subkeys of an HKEY_LOCAL_MACHINE key.
pub fn reg_subkeys(subkey: &str) -> Vec<String> {
    let sk = wide(subkey);
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: NUL-terminated wide string, out pointer to a key handle.
    if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, sk.as_ptr(), 0, KEY_READ, &mut key) } != 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for i in 0.. {
        let mut name = [0u16; 256];
        let mut len = name.len() as u32;
        // SAFETY: `name` holds `len` characters; the optional out parameters are null.
        let rc = unsafe { RegEnumKeyExW(key, i, name.as_mut_ptr(), &mut len, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
        if rc != 0 {
            break;
        }
        out.push(String::from_utf16_lossy(&name[..len as usize]));
    }
    // SAFETY: the key opened above.
    unsafe { RegCloseKey(key) };
    out
}

// ---------------------------------------------------------------- memory, time, cpu

#[derive(Debug, Clone, Copy, Default)]
pub struct Memory {
    pub total: u64,
    pub free: u64,
    /// The commit limit: RAM plus the page files.
    pub commit_limit: u64,
}

pub fn memory() -> Memory {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: a zeroed struct with its length set, as the call asks.
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) == 0 {
            return Memory::default();
        }
        Memory { total: m.ullTotalPhys, free: m.ullAvailPhys, commit_limit: m.ullTotalPageFile }
    }
}

/// Local time: (year, month, day, hour, minute, second).
pub fn local_time() -> (u16, u16, u16, u16, u16, u16) {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    // SAFETY: an out struct.
    unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        (t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
    }
}

/// `yyyyMMdd-HHmmss` in local time (log file names).
pub fn local_stamp() -> String {
    let (y, mo, d, h, mi, s) = local_time();
    format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}")
}

/// `dd/MM/yyyy HH:mm` in local time.
pub fn local_display() -> String {
    let (y, mo, d, h, mi, _) = local_time();
    format!("{d:02}/{mo:02}/{y:04} {h:02}:{mi:02}")
}

/// Physical cores (None when Windows does not say).
pub fn physical_cores() -> Option<u32> {
    use windows_sys::Win32::System::SystemInformation::{GetLogicalProcessorInformation, SYSTEM_LOGICAL_PROCESSOR_INFORMATION};
    let mut len = 0u32;
    // SAFETY: a null buffer asks for the length.
    unsafe { GetLogicalProcessorInformation(std::ptr::null_mut(), &mut len) };
    let n = len as usize / std::mem::size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION>();
    if n == 0 {
        return None;
    }
    // SAFETY: zeroed plain-data structs, `len` bytes of them.
    let mut buf: Vec<SYSTEM_LOGICAL_PROCESSOR_INFORMATION> = (0..n).map(|_| unsafe { std::mem::zeroed() }).collect();
    // SAFETY: as above.
    if unsafe { GetLogicalProcessorInformation(buf.as_mut_ptr(), &mut len) } == 0 {
        return None;
    }
    Some(buf.iter().filter(|i| i.Relationship == 0).count() as u32)
}

// ---------------------------------------------------------------- processes

#[derive(Debug, Clone)]
pub struct Proc {
    pub pid: u32,
    /// The executable's file name (`chrome.exe`).
    pub exe: String,
}

pub fn processes() -> Vec<Proc> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    let mut out = Vec::new();
    // SAFETY: a snapshot handle closed below; entries with dwSize set.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE || snap.is_null() {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut e) != 0 {
            loop {
                out.push(Proc { pid: e.th32ProcessID, exe: from_wide(&e.szExeFile) });
                if Process32NextW(snap, &mut e) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    out
}

/// The command line a process was started with (NtQueryInformationProcess,
/// ProcessCommandLineInformation; Windows 8.1 and later). None when it cannot be read.
pub fn command_line(pid: u32) -> Option<String> {
    use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation};
    use windows_sys::Win32::Foundation::UNICODE_STRING;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: a handle closed below; the call fills `buf` with a UNICODE_STRING whose Buffer
    // points inside `buf` (u64s, so the struct is aligned), its length checked before reading.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = vec![0u64; 512];
        let mut len = 0u32;
        let mut status = NtQueryInformationProcess(h, ProcessCommandLineInformation, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut len);
        if status < 0 && len as usize > buf.len() * 8 {
            buf = vec![0u64; (len as usize).div_ceil(8)];
            status = NtQueryInformationProcess(h, ProcessCommandLineInformation, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut len);
        }
        CloseHandle(h);
        if status < 0 {
            return None;
        }
        let s = &*(buf.as_ptr() as *const UNICODE_STRING);
        let start = buf.as_ptr() as usize;
        let end = start + buf.len() * 8;
        let at = s.Buffer as usize;
        if s.Buffer.is_null() || at < start || at + s.Length as usize > end {
            return None;
        }
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(s.Buffer, s.Length as usize / 2)))
    }
}

/// A process's working set in bytes (0 when it cannot be read).
pub fn working_set(pid: u32) -> u64 {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: a handle closed below; an out struct of the size passed.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return 0;
        }
        let mut c: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let ok = K32GetProcessMemoryInfo(h, &mut c, c.cb) != 0;
        CloseHandle(h);
        if ok { c.WorkingSetSize as u64 } else { 0 }
    }
}

/// The pids of running processes named `exe` (case-insensitive, with `.exe`).
pub fn pids_named(exe: &str) -> Vec<u32> {
    processes().into_iter().filter(|p| p.exe.eq_ignore_ascii_case(exe)).map(|p| p.pid).collect()
}

/// A process followed by its pid (one the launcher did not start, e.g. after an F1 restart).
pub struct Watch {
    handle: HANDLE,
}

// SAFETY: a process handle may be used from any thread.
unsafe impl Send for Watch {}

impl Watch {
    pub fn open(pid: u32) -> Option<Watch> {
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE};
        // SAFETY: plain call; the handle is closed on drop.
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid) };
        (!h.is_null()).then_some(Watch { handle: h })
    }

    /// None while it runs; Some(exit code) once it ended.
    pub fn poll(&self) -> Option<Option<i32>> {
        use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
        // SAFETY: the handle is open.
        unsafe {
            if WaitForSingleObject(self.handle, 0) != 0 {
                return None;
            }
            let mut code = 0u32;
            Some((GetExitCodeProcess(self.handle, &mut code) != 0).then_some(code as i32))
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: the handle opened in `open`.
        unsafe { CloseHandle(self.handle) };
    }
}

// ---------------------------------------------------------------- display adapters

#[derive(Debug, Clone, Default)]
pub struct Adapter {
    pub name: String,
    /// `PCI\VEN_10DE&DEV_2882&...`
    pub device_id: String,
    /// HKLM path of the adapter's video key (`System\CurrentControlSet\Control\Video\{GUID}\0000`).
    pub key: String,
    pub active: bool,
}

/// The display adapters Windows lists (one per adapter, not per output).
pub fn adapters() -> Vec<Adapter> {
    use windows_sys::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW};
    let mut out: Vec<Adapter> = Vec::new();
    for i in 0..32 {
        // SAFETY: an out struct with `cb` set.
        let mut d: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
        d.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
        // SAFETY: as above; a null device name lists adapters.
        if unsafe { EnumDisplayDevicesW(std::ptr::null(), i, &mut d, 0) } == 0 {
            break;
        }
        if d.StateFlags & 0x8 != 0 {
            continue; // mirroring drivers
        }
        let key = from_wide(&d.DeviceKey);
        let key = key.strip_prefix("\\Registry\\Machine\\").or_else(|| key.strip_prefix("\\REGISTRY\\Machine\\")).unwrap_or(&key).to_string();
        let a = Adapter { name: from_wide(&d.DeviceString), device_id: from_wide(&d.DeviceID), key, active: d.StateFlags & 0x1 != 0 };
        match out.iter_mut().find(|o| o.key.eq_ignore_ascii_case(&a.key) && !a.key.is_empty()) {
            Some(o) => o.active |= a.active,
            None => out.push(a),
        }
    }
    out
}

// ---------------------------------------------------------------- console, message box

/// For `--detect` and `--play` started from a console: write to the console the program was
/// started from (this is a windowed program, without one of its own). A redirected output is
/// left as it is.
pub fn attach_parent_console() {
    use windows_sys::Win32::System::Console::{AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_OUTPUT_HANDLE};
    // SAFETY: plain calls.
    unsafe {
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

pub fn message_box(title: &str, text: &str, error: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_ICONINFORMATION, MB_OK};
    let (t, c) = (wide(text), wide(title));
    // SAFETY: NUL-terminated wide strings, no owner window.
    unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | if error { MB_ICONERROR } else { MB_ICONINFORMATION }) };
}

/// The flags that start a console program without a console window, in its own process group
/// (the game must not end with the launcher, nor get its Ctrl+C).
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
pub const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
/// A console window of its own (the preload before a start shows its progress there).
pub const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

/// Windows' "Show animations in Windows" (Settings > Accessibility > Visual effects). Off: the
/// launcher changes state at once instead of animating. Unknown: on.
pub fn animations_enabled() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};
    let mut on: windows_sys::core::BOOL = 1;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL to the pointer.
    let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&mut on as *mut windows_sys::core::BOOL).cast(), 0) };
    ok == 0 || on != 0
}

/// A command that shows no console window.
pub fn quiet(cmd: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(CREATE_NO_WINDOW)
}

/// Which virtual keys (and mouse buttons) are held now, by code (GetAsyncKeyState; 0 and 255 never).
pub fn keys_held() -> [bool; 256] {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    let mut down = [false; 256];
    for (vk, d) in down.iter_mut().enumerate().skip(1).take(254) {
        // SAFETY: a plain query of the key state.
        *d = unsafe { GetAsyncKeyState(vk as i32) } < 0;
    }
    down
}

/// Encrypts `data` for the current Windows user (DPAPI, CryptProtectData).
pub fn dpapi_protect(data: &[u8]) -> Option<Vec<u8>> {
    dpapi(data, true)
}

/// Decrypts what `dpapi_protect` made (only the same user on the same machine can).
pub fn dpapi_unprotect(data: &[u8]) -> Option<Vec<u8>> {
    dpapi(data, false)
}

fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    // SAFETY: plain calls with valid blobs; the output buffer is LocalAlloc'ed by Windows and freed here.
    let ok = unsafe {
        if protect {
            CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        }
    };
    if ok == 0 || out.pbData.is_null() {
        return None;
    }
    // SAFETY: Windows wrote cbData bytes at pbData.
    let v = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec() };
    unsafe { LocalFree(out.pbData as _) };
    Some(v)
}

/// `n` random bytes from the system's generator.
pub fn random_bytes(n: usize) -> Vec<u8> {
    use windows_sys::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
    let mut v = vec![0u8; n];
    // SAFETY: writes n bytes into v.
    let st = unsafe { BCryptGenRandom(std::ptr::null_mut(), v.as_mut_ptr(), n as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    if st != 0 {
        // never expected; fall back to the clock and the process id
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        for (i, b) in v.iter_mut().enumerate() {
            *b = ((t >> ((i % 16) * 8)) as u8) ^ (std::process::id() as u8).wrapping_mul(i as u8 + 1);
        }
    }
    v
}

/// The Windows display language's primary language is Portuguese.
pub fn ui_language_is_portuguese() -> bool {
    // SAFETY: a plain query.
    let lang = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    lang & 0x3ff == 0x16
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_a_process_command_line() {
        // this test's own process: Windows hands back the program it was started as
        let own = super::command_line(std::process::id()).expect("own command line");
        let exe = std::env::current_exe().unwrap();
        let name = exe.file_stem().unwrap().to_string_lossy().to_lowercase();
        assert!(own.to_lowercase().contains(&name), "{own}");
        // a process that is not there
        assert_eq!(super::command_line(0xFFFF_FFF0), None);
    }

    #[test]
    fn dpapi_round_trip() {
        let secret = b"sk-ant-test-0123456789";
        let enc = super::dpapi_protect(secret).expect("protect");
        assert_ne!(enc.as_slice(), secret.as_slice());
        assert_eq!(super::dpapi_unprotect(&enc).as_deref(), Some(secret.as_slice()));
        assert!(super::dpapi_unprotect(b"not a blob").is_none());
        assert_eq!(super::random_bytes(16).len(), 16);
    }
}
