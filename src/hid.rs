//! The keyboard's HID++ channel: one handle, one outstanding overlapped read.
use crate::{Result, wide};
use std::collections::VecDeque;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Devices::HumanInterfaceDevice::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::IO::*;
use windows_sys::Win32::System::Threading::*;

pub const REPORT_LEN: usize = 20;
pub type Report = [u8; REPORT_LEN];
const REPORT_ID: u8 = 0x11;
const WIRED: u8 = 0xFF; // device index of a directly connected device
const REPLY_TIMEOUT: Duration = Duration::from_secs(1);

pub struct Hid {
    handle: HANDLE,
    /// 1-15, echoed in replies: tells ours from other programs'.
    software_id: u8,
    read_event: HANDLE,
    write_event: HANDLE,
    // Boxed: the kernel writes to both while a read is outstanding.
    overlapped: Box<OVERLAPPED>,
    buffer: Box<Report>,
    reading: bool,
    /// Key notices and other programs' replies seen while waiting for ours.
    pub notices: VecDeque<Report>,
}

fn last_error(what: &str) -> String {
    format!("{what}: {}", std::io::Error::last_os_error())
}

/// Every HID device that is plugged in.
fn interface_paths() -> Vec<String> {
    unsafe {
        let mut guid = std::mem::zeroed();
        HidD_GetHidGuid(&mut guid);
        let mut len = 0;
        if CM_Get_Device_Interface_List_SizeW(
            &mut len,
            &guid,
            null(),
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        ) != CR_SUCCESS
        {
            return Vec::new();
        }
        let mut list = vec![0u16; len as usize];
        if CM_Get_Device_Interface_ListW(
            &guid,
            null(),
            list.as_mut_ptr(),
            len,
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        ) != CR_SUCCESS
        {
            return Vec::new();
        }
        list.split(|&c| c == 0)
            .filter(|s| !s.is_empty())
            .map(String::from_utf16_lossy)
            .collect()
    }
}

/// True for the vendor-defined collection that carries 20-byte HID++ reports.
fn is_hidpp(handle: HANDLE) -> bool {
    unsafe {
        let mut parsed = std::mem::zeroed();
        if !HidD_GetPreparsedData(handle, &mut parsed) {
            return false;
        }
        let mut caps: HIDP_CAPS = std::mem::zeroed();
        HidP_GetCaps(parsed, &mut caps);
        HidD_FreePreparsedData(parsed);
        caps.UsagePage >= 0xFF00
            && caps.InputReportByteLength as usize == REPORT_LEN
            && caps.OutputReportByteLength as usize == REPORT_LEN
    }
}

impl Hid {
    pub fn open(vid: u16, pid: u16, software_id: u8) -> Result<Self> {
        let wanted = format!("vid_{vid:04x}&pid_{pid:04x}");
        for path in interface_paths() {
            if !path.to_lowercase().contains(&wanted) {
                continue;
            }
            let handle = unsafe {
                CreateFileW(
                    wide(&path).as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    null(),
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED,
                    null_mut(),
                )
            };
            // Windows keeps the typing collections to itself, so those fail here.
            if handle == INVALID_HANDLE_VALUE {
                continue;
            }
            if !is_hidpp(handle) {
                unsafe { CloseHandle(handle) };
                continue;
            }
            let mut hid = unsafe {
                Hid {
                    handle,
                    software_id,
                    read_event: CreateEventW(null(), 1, 0, null()),
                    write_event: CreateEventW(null(), 1, 0, null()),
                    overlapped: Box::new(std::mem::zeroed()),
                    buffer: Box::new([0; REPORT_LEN]),
                    reading: false,
                    notices: VecDeque::new(),
                }
            };
            hid.start_read()?;
            return Ok(hid);
        }
        Err("G815 not found".into())
    }

    /// Signalled when a report has arrived (or the keyboard has gone).
    pub fn read_event(&self) -> HANDLE {
        self.read_event
    }

    fn start_read(&mut self) -> Result<()> {
        unsafe {
            *self.overlapped = std::mem::zeroed();
            self.overlapped.hEvent = self.read_event;
            let ok = ReadFile(
                self.handle,
                self.buffer.as_mut_ptr(),
                REPORT_LEN as u32,
                null_mut(),
                &mut *self.overlapped,
            );
            if ok == 0 && GetLastError() != ERROR_IO_PENDING {
                return Err(last_error("keyboard disconnected"));
            }
        }
        self.reading = true;
        Ok(())
    }

    /// Next report, waiting up to `timeout`.
    pub fn read(&mut self, timeout: Duration) -> Result<Option<Report>> {
        unsafe {
            if WaitForSingleObject(self.read_event, timeout.as_millis() as u32) != WAIT_OBJECT_0 {
                return Ok(None);
            }
            let mut got = 0;
            let ok = GetOverlappedResult(self.handle, &*self.overlapped, &mut got, 0);
            self.reading = false;
            if ok == 0 {
                return Err(last_error("keyboard disconnected"));
            }
        }
        let report = *self.buffer;
        self.start_read()?;
        Ok(Some(report))
    }

    fn write(&mut self, report: &Report) -> Result<()> {
        unsafe {
            let mut ov: OVERLAPPED = std::mem::zeroed();
            ov.hEvent = self.write_event;
            let mut sent = 0;
            if WriteFile(
                self.handle,
                report.as_ptr(),
                REPORT_LEN as u32,
                null_mut(),
                &mut ov,
            ) == 0
                && GetLastError() != ERROR_IO_PENDING
            {
                return Err(last_error("write failed"));
            }
            if WaitForSingleObject(self.write_event, REPLY_TIMEOUT.as_millis() as u32)
                != WAIT_OBJECT_0
            {
                CancelIoEx(self.handle, &ov);
            }
            // Waits for completion or cancellation, so `ov` never outlives its use.
            if GetOverlappedResult(self.handle, &ov, &mut sent, 1) == 0 {
                return Err(last_error("write failed"));
            }
        }
        Ok(())
    }

    /// Call a function by feature index and return the 16 reply bytes.
    pub fn call(&mut self, index: u8, function: u8, params: &[u8]) -> Result<[u8; 16]> {
        let tag = function << 4 | self.software_id;
        let mut request = [0; REPORT_LEN];
        request[..4].copy_from_slice(&[REPORT_ID, WIRED, index, tag]);
        request[4..4 + params.len()].copy_from_slice(params);
        self.write(&request)?;
        let deadline = Instant::now() + REPLY_TIMEOUT;
        while let Some(r) = self.read(deadline.saturating_duration_since(Instant::now()))? {
            if r[0] != REPORT_ID || r[1] != WIRED {
                continue;
            }
            if r[2] == index && r[3] == tag {
                return Ok(r[4..].try_into().unwrap());
            }
            if matches!(r[2], 0x8F | 0xFF) && r[3] == index && r[4] == tag {
                return Err(format!(
                    "keyboard refused feature {index} function {function}: error {}",
                    r[5]
                ));
            }
            self.notices.push_back(r);
        }
        Err("no reply from the keyboard".into())
    }
}

impl Drop for Hid {
    fn drop(&mut self) {
        unsafe {
            if self.reading {
                let mut got = 0;
                CancelIoEx(self.handle, &*self.overlapped);
                GetOverlappedResult(self.handle, &*self.overlapped, &mut got, 1);
            }
            for h in [self.handle, self.read_event, self.write_event] {
                CloseHandle(h);
            }
        }
    }
}
