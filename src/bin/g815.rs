//! Console companion to g815d.
use g815::config::Config;
use g815::keyboard::{CONSOLE_ID, Keyboard};
use g815::{Result, onboard, saved, service};
use std::path::Path;
use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
use windows_sys::core::BOOL;

const USAGE: &str = "g815 status            show what the keyboard is doing
g815 brightness 0-100  set the keyboard's own brightness
g815 test              run here, printing side-key actions without doing them
g815 check             look for mistakes in the settings files
g815 theme next        go to the next saved theme, or: previous
g815 save preview      show what would be stored in the keyboard itself
g815 save              store it, for when g815d is not running
g815 save undo         put back what the keyboard had before the first save
g815 stop              stop g815d (or a test) and hand control back
g815 restore           hand control back after a crash";

unsafe extern "system" fn stop_quietly(_: u32) -> BOOL {
    service::stop().into()
}

fn run(args: &[&str]) -> Result<()> {
    match args {
        ["status"] => {
            let mut kb = Keyboard::open(CONSOLE_ID)?;
            println!(
                "Background program: {}",
                if service::is_running() {
                    "running"
                } else {
                    "not running"
                }
            );
            println!(
                "Mode:       {}",
                if kb.software_mode()? {
                    "software"
                } else {
                    "onboard profiles"
                }
            );
            println!(
                "Lights set: {}",
                if kb.software_lights()? {
                    "by software"
                } else {
                    "by the keyboard"
                }
            );
            println!("Brightness: {}%", kb.brightness()?);
        }
        ["brightness", n] => {
            let n = n
                .parse()
                .ok()
                .filter(|n| *n <= 100)
                .ok_or("brightness must be 0-100")?;
            let mut kb = Keyboard::open(CONSOLE_ID)?;
            kb.set_brightness(n)?;
            println!("Brightness: {}%", kb.brightness()?);
        }
        ["check"] => {
            let problems = Config::load(&service::config_path())?.problems;
            if !problems.is_empty() {
                return Err(problems.join("\nError: "));
            }
            println!("All settings are fine");
        }
        ["theme", way @ ("next" | "previous")] => {
            let path = service::config_path();
            let folder = path.parent().unwrap_or(Path::new(""));
            saved::flip(folder, *way == "next")?;
            let look = &Config::load(&path)?.base;
            let name = saved::name_of(folder, look);
            println!("{}", name.unwrap_or("There are no saved themes".into()));
        }
        ["save", rest @ ..] => {
            let path = service::config_path();
            let plan = onboard::Plan::new(&Config::load(&path)?);
            let changed = match rest {
                ["preview"] => {
                    println!("{}", plan.summary.join("\n"));
                    return Ok(());
                }
                [] => onboard::save(&mut Keyboard::open(CONSOLE_ID)?, &path, &plan)?,
                ["undo"] => onboard::undo(&mut Keyboard::open(CONSOLE_ID)?, &path)?,
                _ => return Err("use: g815 save, g815 save preview or g815 save undo".into()),
            };
            println!("Done and checked. {changed} of 3 stored profiles changed");
        }
        ["test"] => {
            // Ctrl+C hands control back first, as `g815 stop` does.
            unsafe { SetConsoleCtrlHandler(Some(stop_quietly), 1) };
            service::Service::new(service::config_path(), true, |l| println!("{l}"))?.run()?
        }
        ["stop"] if service::stop() => println!("Stopping"),
        ["stop"] => return Err("not running".into()),
        ["restore"] if service::is_running() => return Err("still running, use: g815 stop".into()),
        ["restore"] => {
            Keyboard::open(CONSOLE_ID)?.give_back()?;
            println!("Control handed back to the keyboard");
        }
        _ => println!("{USAGE}"),
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&args.iter().map(String::as_str).collect::<Vec<_>>()) {
        eprintln!("Error: {e}");
        std::process::exit(1);
    }
}
