//! The background program: no window, status in g815.log next to it.
#![windows_subsystem = "windows"]
use g815::service::{self, Service};
use std::io::Write;

fn main() {
    // A second copy leaves quietly, without touching the first one's log.
    if service::is_running() {
        std::process::exit(1);
    }
    let path = service::config_path();
    let mut file = std::fs::File::create(path.with_file_name("g815.log")).ok();
    let mut log = move |line: &str| {
        if let Some(f) = &mut file {
            let _ = writeln!(f, "{line}");
        }
    };
    let result = Service::new(path, false, &mut log).and_then(|mut service| service.run());
    if let Err(e) = result {
        log(&format!("Stopped: {e}"));
        std::process::exit(1);
    }
}
