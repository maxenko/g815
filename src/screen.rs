//! The colors on the primary display, as a picture far too small to read anything in.
//! Used only while the screen mode is playing. Nothing is stored.
//!
//! Windows takes as long to hand over a whole large display as the keyboard takes for
//! a few updates, and the processor works all that time. A thin strip is almost free, but
//! still has to wait its turn. So a thread of its own reads one strip after the other.
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

/// The size of the picture: two dots for each key width.
pub const WIDTH: usize = 48;
pub const HEIGHT: usize = 15;
/// Blue, green, red and nothing.
type Row = [[u8; 4]; WIDTH];
/// From the top left.
pub type Picture = [Row; HEIGHT];

/// How many lines of the display a strip has. They are averaged into one row.
const LINES: i32 = 24;
/// The rest between pictures, while the display changes and while it does not.
const REST: Duration = Duration::from_millis(10);
const REST_STILL: Duration = Duration::from_millis(200);

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    /// None if there is nothing to see, such as on a locked PC.
    picture: Mutex<Option<Picture>>,
}

/// Looks at the display for as long as it exists.
pub struct Screen(Arc<Shared>);

impl Screen {
    pub fn new() -> Self {
        let shared = Arc::new(Shared::default());
        let ours = shared.clone();
        std::thread::spawn(move || watch(&ours));
        Self(shared)
    }

    pub fn picture(&self) -> Option<Picture> {
        *self
            .0
            .picture
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.0.stop.store(true, Ordering::Relaxed);
    }
}

fn watch(shared: &Shared) {
    let Some(strip) = Strip::new() else { return };
    let mut before = None;
    loop {
        let mut picture = Some([[[0; 4]; WIDTH]; HEIGHT]);
        for n in 0..HEIGHT {
            if shared.stop.load(Ordering::Relaxed) {
                return;
            }
            match (strip.read(n), &mut picture) {
                (Some(row), Some(picture)) => picture[n] = row,
                _ => {
                    picture = None;
                    break;
                }
            }
        }
        *shared
            .picture
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = picture;
        let still = picture == before;
        before = picture;
        std::thread::sleep(if still { REST_STILL } else { REST });
    }
}

/// One row of the picture.
struct Strip {
    /// Draws into `bitmap`, whose memory is `row`.
    context: HDC,
    bitmap: HBITMAP,
    row: *const Row,
}

impl Strip {
    fn new() -> Option<Self> {
        unsafe {
            // Or Windows would pretend that the display is smaller. For this thread only.
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let mut about: BITMAPINFO = std::mem::zeroed();
            about.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            about.bmiHeader.biWidth = WIDTH as i32;
            about.bmiHeader.biHeight = 1;
            about.bmiHeader.biPlanes = 1;
            about.bmiHeader.biBitCount = 32;
            let context = CreateCompatibleDC(null_mut());
            let (usage, mut row) = (DIB_RGB_COLORS, null_mut());
            let bitmap = CreateDIBSection(context, &about, usage, &mut row, null_mut(), 0);
            if context.is_null() || bitmap.is_null() {
                DeleteDC(context);
                return None;
            }
            SelectObject(context, bitmap);
            // Averages what falls on a dot, rather than picking one pixel of it.
            SetStretchBltMode(context, HALFTONE as _);
            Some(Self {
                context,
                bitmap,
                row: row.cast(),
            })
        }
    }

    /// Read a row of the picture from the middle of its part of the display.
    fn read(&self, n: usize) -> Option<Row> {
        unsafe {
            // Asked every time, as the display can change.
            let (width, height) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            let lines = LINES.min(height / HEIGHT as i32);
            let middle = (2 * n as i32 + 1) * height / (2 * HEIGHT as i32);
            let (to, from) = (self.context, GetDC(null_mut()));
            let top = middle - lines / 2;
            let size = WIDTH as i32;
            let read = StretchBlt(to, 0, 0, size, 1, from, 0, top, width, lines, SRCCOPY);
            ReleaseDC(null_mut(), from);
            GdiFlush(); // the dots may still be on their way
            (read != 0).then(|| *self.row)
        }
    }
}

impl Drop for Strip {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.context);
            DeleteObject(self.bitmap);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs a display and an unlocked PC, so only on request. Prints the time it
    /// takes, and nothing of what is on the screen.
    #[test]
    #[ignore]
    fn a_picture_of_the_display_is_ready_quickly() {
        let strip = Strip::new().unwrap();
        let start = std::time::Instant::now();
        let rows: Vec<Row> = (0..HEIGHT).map(|n| strip.read(n).unwrap()).collect();
        println!("{:?} for a picture", start.elapsed());
        assert!(
            rows.iter().flatten().any(|dot| dot[..3] != [0; 3]),
            "all black"
        );
        let screen = Screen::new();
        std::thread::sleep(Duration::from_millis(600));
        assert!(screen.picture().is_some());
    }
}
