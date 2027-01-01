//! The background program: no window, status in g815.log next to it.
#![windows_subsystem = "windows"]
use g815::service::{Service, config_path};
use std::io::Write;

fn main() {
    let path = config_path();
    let log_path = path.with_file_name("g815.log");
    let mut file = None;
    // Opened on the first message, so a second copy cannot clear the first one's log.
    let log = move |line: &str| {
        let file = file.get_or_insert_with(|| std::fs::File::create(&log_path).ok());
        if let Some(f) = file {
            let _ = writeln!(f, "{line}");
        }
    };
    let Ok(mut service) = Service::new(path.clone(), false, log) else {
        std::process::exit(1)
    };
    if let Err(e) = service.run() {
        let _ = std::fs::write(path.with_file_name("g815.log"), format!("Stopped: {e}\n"));
        std::process::exit(1);
    }
}
