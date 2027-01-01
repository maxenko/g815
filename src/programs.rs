//! Which program is in front, and which are running. Names come from Windows' list of
//! processes, so no other program is ever opened or read.
use crate::{Result, wide};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicPtr, Ordering};
use std::thread::JoinHandle;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::BOOL;

/// Every process as its id and lower-case file name.
fn processes() -> Vec<(u32, String)> {
    let mut all = Vec::new();
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return all;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(list, &mut entry);
        while more != 0 {
            let name = &entry.szExeFile;
            let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
            let name = String::from_utf16_lossy(&name[..end]).to_lowercase();
            all.push((entry.th32ProcessID, name));
            more = Process32NextW(list, &mut entry);
        }
        CloseHandle(list);
    }
    all
}

fn owner(window: HWND) -> u32 {
    let mut id = 0;
    unsafe {
        // Store apps sit inside a frame that belongs to Windows.
        let class = wide("Windows.UI.Core.CoreWindow");
        let inner = FindWindowExW(window, null_mut(), class.as_ptr(), null());
        let window = if inner.is_null() { window } else { inner };
        GetWindowThreadProcessId(window, &mut id);
    }
    id
}

/// What is running now.
pub struct Programs {
    /// The program in front, if any.
    pub front: Option<String>,
    all: Vec<(u32, String)>,
}

impl Programs {
    pub fn now() -> Self {
        let all = processes();
        let window = unsafe { GetForegroundWindow() };
        let id = if window.is_null() { 0 } else { owner(window) };
        let front = all
            .iter()
            .find(|p| p.0 == id && id != 0)
            .map(|p| p.1.clone());
        Self { front, all }
    }

    #[cfg(test)]
    pub(crate) fn of(names: &[&str]) -> Self {
        let all = names.iter().map(|n| (1, n.to_string())).collect();
        Self { front: None, all }
    }

    pub fn is_running(&self, name: &str) -> bool {
        self.all.iter().any(|p| p.1 == name)
    }
}

/// The folder a running program was started from. Meant for our own programs: it asks
/// Windows about that process, with the least access there is.
pub fn folder_of(name: &str) -> Option<PathBuf> {
    let id = processes().into_iter().find(|p| p.1 == name)?.0;
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return None;
        }
        let found = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut length);
        CloseHandle(process);
        if found == 0 {
            return None;
        }
    }
    let path = PathBuf::from(String::from_utf16_lossy(&path[..length as usize]));
    path.parent().map(Path::to_path_buf)
}

/// Programs with a window: file name and window title.
pub fn with_windows() -> Vec<(String, String)> {
    unsafe extern "system" fn each(window: HWND, list: LPARAM) -> BOOL {
        unsafe {
            let list = &mut *(list as *mut Vec<(u32, String)>);
            let mut title = [0u16; 200];
            let length = GetWindowTextW(window, title.as_mut_ptr(), 200) as usize;
            if IsWindowVisible(window) != 0 && length > 0 {
                list.push((owner(window), String::from_utf16_lossy(&title[..length])));
            }
        }
        1
    }
    let mut windows: Vec<(u32, String)> = Vec::new();
    unsafe { EnumWindows(Some(each), &mut windows as *mut _ as LPARAM) };
    let all = processes();
    let mut found: Vec<(String, String)> = Vec::new();
    for (id, title) in windows {
        if let Some((_, name)) = all.iter().find(|p| p.0 == id)
            && !found.iter().any(|f| f.0 == *name)
        {
            found.push((name.clone(), title));
        }
    }
    found.sort();
    found
}

static CHANGED: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(null_mut());

unsafe extern "system" fn changed(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    unsafe { SetEvent(CHANGED.load(Ordering::Acquire)) };
}

/// Sets an event whenever another window comes to the front. Windows calls us;
/// nothing is polled. There is at most one of these.
pub struct Watcher {
    event: HANDLE,
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Watcher {
    pub fn start() -> Result<Self> {
        let event = unsafe { CreateEventW(null(), 0, 0, null()) };
        if event.is_null() {
            return Err("cannot watch for program changes".into());
        }
        CHANGED.store(event, Ordering::Release);
        let (ready, started) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || unsafe {
            let mut message: MSG = std::mem::zeroed();
            // Makes the message queue, so the request to quit cannot be missed.
            PeekMessageW(&mut message, null_mut(), 0, 0, PM_NOREMOVE);
            let event = EVENT_SYSTEM_FOREGROUND;
            let hook = SetWinEventHook(
                event,
                event,
                null_mut(),
                Some(changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            let _ = ready.send((!hook.is_null()).then(|| GetCurrentThreadId()));
            if !hook.is_null() {
                while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                    DispatchMessageW(&message);
                }
                UnhookWinEvent(hook);
            }
        });
        let thread_id = started.recv().ok().flatten().unwrap_or(0);
        let watcher = Self {
            event,
            thread_id,
            thread: Some(thread),
        };
        if thread_id == 0 {
            return Err("cannot watch for program changes".into());
        }
        Ok(watcher)
    }

    pub fn event(&self) -> HANDLE {
        self.event
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        CHANGED.store(null_mut(), Ordering::Release);
        unsafe { CloseHandle(self.event) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_programs_are_found_by_name() {
        let me = std::env::current_exe().unwrap();
        let me = me.file_name().unwrap().to_str().unwrap().to_lowercase();
        let now = Programs::now();
        assert!(now.is_running(&me) && !now.is_running("no-such-program.exe"));
        let folder = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();
        assert_eq!(folder_of(&me), Some(folder));
        assert_eq!(folder_of("no-such-program.exe"), None);
        drop(Watcher::start().unwrap()); // stops cleanly
        drop(Watcher::start().unwrap());
    }
}
