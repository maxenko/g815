//! Designs light themes in a window drawn by Windows' own WebView2. Themes reach
//! the keyboard through theme.toml, which g815d watches.
#![windows_subsystem = "windows"]
mod themes;

use g815::config::{Config, MACRO_FILE, PROFILE_FILE, THEME_FILE};
use g815::keyboard::{DESIGNER_ID, Keyboard};
use g815::player::{Frame, Player};
use g815::values::{Rgb, led};
use g815::{actions, input, layout, onboard, programs, service};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tao::dpi::{LogicalSize, PhysicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::{IconExtWindows, WindowBuilderExtWindows};
use tao::window::{Icon, Theme, WindowBuilder};
use themes::{SETTINGS_FILE, Skin, Themes, to_toml};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXICON, SM_CXSMICON, SYSTEM_METRICS_INDEX,
};
use wry::{WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

const SECOND: Duration = Duration::from_secs(1);
/// How often to look for edits made outside this window.
const SYNC: Duration = Duration::from_millis(250);

/// Plays what is being edited at the speed the keyboard can follow.
struct Preview {
    leds: Vec<u8>,
    player: Option<Player>,
    started: Instant,
    /// When the colors change next.
    due: Option<Instant>,
    shown: BTreeMap<u8, Rgb>,
    /// The changes of the last second.
    updates: VecDeque<Instant>,
}

impl Preview {
    fn play(&mut self, player: Player) {
        self.player = Some(player);
        self.started = Instant::now();
        self.due = Some(self.started);
        self.updates.clear();
    }

    /// The message for the page, if something changed.
    fn step(&mut self, now: Instant) -> Option<Value> {
        if self.due.is_none_or(|due| due > now) {
            return None;
        }
        let elapsed = now - self.started;
        match self.player.as_mut()?.frame(&self.leds, 1, elapsed) {
            Frame::BuiltIn(_) => {
                self.due = None;
                self.shown.clear();
                Some(json!({"type": "builtin"}))
            }
            Frame::Colors(colors, next) => {
                let busy = g815::keyboard::update_time(&self.shown, &colors);
                self.due = next.map(|n| now + n.max(busy));
                let changed = colors != self.shown;
                if changed {
                    self.updates.push_back(now);
                }
                self.shown = colors;
                let hex: String = self
                    .leds
                    .iter()
                    .map(|l| self.shown[l].map(|c| format!("{c:02x}")).concat())
                    .collect();
                changed.then(
                    || json!({"type": "frame", "colors": hex, "ms": elapsed.as_millis() as u64}),
                )
            }
        }
    }

    fn rate(&mut self, now: Instant) -> usize {
        while self.updates.front().is_some_and(|t| now - *t > SECOND) {
            self.updates.pop_front();
        }
        self.updates.len()
    }
}

struct App {
    themes: Themes,
    folder: PathBuf,
    skin: Skin,
    preview: Preview,
    /// The whole theme, while theme.toml may hold only a part of it, such as the one
    /// frame that is being edited. It has to be written back before leaving.
    whole_theme: Option<String>,
    /// For results that take a while, which come back as if the page had sent them.
    later: EventLoopProxy<String>,
}

impl App {
    fn list(&self) -> Value {
        json!({"type": "themes", "names": self.themes.list()})
    }

    /// What a file holds, for the page; a mistake in it becomes an error there.
    fn message(&mut self, file: &str) -> Value {
        let message = match file {
            MACRO_FILE => self
                .themes
                .macros()
                .map(|(data, keys)| json!({"type": "macros", "data": data, "keys": keys})),
            PROFILE_FILE => self
                .themes
                .profiles()
                .map(|data| json!({"type": "profiles", "data": data})),
            _ => self.themes.current().map(|look| {
                let name = self.themes.open_current();
                json!({"type": "theme", "look": look, "name": name})
            }),
        };
        message.unwrap_or_else(|text| json!({"type": "error", "text": text}))
    }

    /// Messages about files that something else has changed.
    fn sync(&mut self) -> Vec<Value> {
        let changes = self.themes.changes();
        let mut replies = Vec::new();
        let changed = |file| changes.files.contains(&file);
        // A side key may have gone to another theme while this one was being edited.
        let replaced = self.whole_theme.take_if(|_| changed(THEME_FILE));
        if let Some(Err(text)) = replaced.map(|whole| self.themes.keep(&whole)) {
            replies.push(json!({"type": "error", "text": text}));
        }
        if changes.saved_themes {
            replies.push(self.list());
        }
        let settings = changed(SETTINGS_FILE);
        // The theme in the settings counts only while there is no theme file.
        if changed(THEME_FILE) || settings && !self.themes.has_theme() {
            replies.push(self.message(THEME_FILE));
        }
        // Profiles name macros, so the macros go first.
        if settings || changed(MACRO_FILE) {
            replies.push(self.message(MACRO_FILE));
        }
        if changed(PROFILE_FILE) {
            replies.push(self.message(PROFILE_FILE));
        }
        replies
    }

    /// Leave the whole theme on the keyboard, not the part that was being edited.
    fn restore(&mut self) -> Result<(), String> {
        if let Some(whole) = &self.whole_theme {
            self.themes.apply(whole)?;
            self.whole_theme = None;
        }
        Ok(())
    }

    /// Write to the keyboard's own memory. Takes a few seconds, so not on this thread.
    fn store(&self, undo: bool) -> Result<(), String> {
        let settings = self.folder.join(SETTINGS_FILE);
        let plan = onboard::Plan::new(&Config::load(&settings)?);
        let later = self.later.clone();
        std::thread::spawn(move || {
            let result = Keyboard::open(DESIGNER_ID).and_then(|mut kb| match undo {
                true => onboard::undo(&mut kb, &settings),
                false => onboard::save(&mut kb, &settings, &plan),
            });
            let text = match (&result, undo) {
                (Err(e), _) => e.clone(),
                (Ok(0), _) => "The keyboard already had exactly this.".into(),
                (Ok(_), true) => "The keyboard has its original profiles back.".into(),
                (Ok(_), false) => "Saved, and checked by reading it back.".into(),
            };
            let message = json!({"do": "stored", "text": text, "failed": result.is_err()});
            let _ = later.send_event(message.to_string());
        });
        Ok(())
    }

    /// Handle a message from the page; the replies go back to it.
    fn handle(&mut self, message: &str) -> Result<Vec<Value>, String> {
        let m: Value = serde_json::from_str(message).map_err(|e| e.to_string())?;
        let name = m["name"].as_str().unwrap_or("");
        Ok(match m["do"].as_str() {
            Some("start") => {
                let keys: Vec<Value> = layout::keys()
                    .iter()
                    .map(|k| json!({"name": k.name, "label": k.label, "x": k.x, "y": k.y, "w": k.w, "h": k.h, "press": input::key(k.name).is_some()}))
                    .collect();
                let (look, problem) = match self.themes.current() {
                    Ok(look) => (look, None),
                    Err(text) => (None, Some(json!({"type": "error", "text": text}))),
                };
                let open = self.themes.open_current();
                let start = json!({"type": "start", "keys": keys, "look": look, "name": open,
                    "skin": self.skin.name()});
                let mut replies = vec![self.list(), start];
                replies.extend([PROFILE_FILE, MACRO_FILE].map(|f| self.message(f)));
                replies.extend(problem);
                replies
            }
            Some("profiles") => {
                self.themes.set_profiles(&m["data"])?;
                vec![]
            }
            // Is this an action g815d knows? The page then puts it on a side key.
            Some("action") => {
                let value = toml::Value::try_from(&m["value"]).map_err(|e| e.to_string())?;
                actions::action(&value)?;
                vec![json!({"type": "action", "value": m["value"]})]
            }
            Some("programs") => {
                let own = ["g815-designer.exe", "explorer.exe"];
                let mut list = programs::with_windows();
                list.retain(|p| !own.contains(&p.0.as_str()));
                vec![json!({"type": "programs", "list": list})]
            }
            // Play a saved theme in the window only, or `look` if none is named.
            Some("peek") => {
                let usual = m["look"].clone();
                let (look, problem) = match self.themes.load(name) {
                    _ if name.is_empty() => (usual, None),
                    Ok(look) => (look, None),
                    // g815d keeps the usual theme then, so show that.
                    Err(text) => (usual, Some(json!({"type": "error", "text": text}))),
                };
                self.preview.play(Player::new(to_toml(&look)?.1));
                self.preview.shown.clear();
                let peek = json!({"type": "peek", "look": look});
                std::iter::once(peek).chain(problem).collect()
            }
            Some("macros") => {
                self.themes.set_macros(&m["data"])?;
                vec![]
            }
            // Show what is being edited, here and on the keyboard. `look` is the whole
            // theme and `now` the part to show, such as one frame. With `write` false
            // nothing was edited, so no file is touched.
            Some("show") => {
                let (text, look) = to_toml(&m["now"])?;
                let full = to_toml(&m["look"])?.0;
                if m["restart"] == true
                    || self
                        .preview
                        .player
                        .as_ref()
                        .is_none_or(|p| *p.look() != look)
                {
                    self.preview.play(Player::new(look));
                }
                if m["write"] == false {
                    self.whole_theme = None;
                } else if m["live"] == true {
                    self.whole_theme = Some(full);
                    self.themes.apply(&text)?;
                } else {
                    self.restore()?;
                }
                vec![]
            }
            // A key pressed or clicked here, for the preview's own game.
            Some("press") => {
                if let (Some(player), Some(led)) = (&mut self.preview.player, led(name)) {
                    player.press(led);
                    self.preview.due = Some(Instant::now());
                }
                vec![]
            }
            Some("load") => {
                vec![
                    json!({"type": "loaded", "name": name, "edit": m["edit"], "look": self.themes.open(name)?}),
                ]
            }
            Some("save") => {
                if !self.themes.save(name, &m["look"], m["force"] == true)? {
                    return Ok(vec![json!({"type": "conflict", "name": name})]);
                }
                vec![
                    self.list(),
                    json!({"type": "saved", "name": name, "quiet": m["quiet"]}),
                ]
            }
            Some("delete") => {
                self.themes.delete(name)?;
                vec![self.list(), json!({"type": "deleted", "name": name})]
            }
            Some("skin") => {
                self.skin = Skin::named(name).ok_or("unknown window colors")?;
                self.themes.set_skin(self.skin)?;
                vec![]
            }
            // What "Save to keyboard" would store, for the user to read first.
            Some("store preview") => {
                let settings = self.folder.join(SETTINGS_FILE);
                let plan = onboard::Plan::new(&Config::load(&settings)?);
                let undo = onboard::has_backup(&settings);
                vec![json!({"type": "store", "summary": plan.summary, "undo": undo})]
            }
            Some("store") => {
                self.store(m["undo"] == true)?;
                vec![]
            }
            Some("stored") => {
                vec![json!({"type": "stored", "text": m["text"], "failed": m["failed"]})]
            }
            Some("run") => {
                let program = self.folder.join("g815d.exe");
                let started = std::process::Command::new(&program).spawn();
                started.map_err(|e| format!("{}: {e}", program.display()))?;
                vec![]
            }
            _ => vec![],
        })
    }
}

/// The page in one piece, so it never has to load anything. The scripts share one
/// scope, and each uses what the ones before it define.
fn page() -> String {
    let script = [
        include_str!("page/data.js"),
        include_str!("page/state.js"),
        include_str!("page/lights.js"),
        include_str!("page/macros.js"),
        include_str!("page/profiles.js"),
        include_str!("page/storage.js"),
        include_str!("page/host.js"),
    ]
    .join("\n");
    include_str!("page/index.html")
        .replacen("/*STYLE*/", include_str!("page/style.css"), 1)
        .replacen("/*SCRIPT*/", &script, 1)
}

fn send(view: &WebView, message: &Value) {
    // As text to parse, because written as code a macro named __proto__ would be lost.
    let text = Value::String(message.to_string());
    // Only fails while the page is closing.
    let _ = view.evaluate_script(&format!("host(JSON.parse({text}))"));
}

fn title_bar(skin: Skin) -> Theme {
    if skin == Skin::Grey {
        Theme::Light
    } else {
        Theme::Dark
    }
}

/// The program's own icon, in the size Windows wants for this place.
fn icon(size: SYSTEM_METRICS_INDEX) -> Option<Icon> {
    let size = unsafe { GetSystemMetrics(size) } as u32;
    Icon::from_resource(1, Some(PhysicalSize::new(size, size))).ok()
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    // Another folder can be given, to try things without touching the real theme.
    let folder = match std::env::args_os().nth(1) {
        Some(folder) => PathBuf::from(folder),
        // The folder g815d reads, wherever this copy of the designer is.
        None => programs::folder_of("g815d.exe").unwrap_or_else(|| {
            let own = service::config_path();
            own.parent().unwrap_or(Path::new(".")).to_path_buf()
        }),
    };
    let events = EventLoopBuilder::<String>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("G815 Designer")
        .with_window_icon(icon(SM_CXSMICON))
        .with_taskbar_icon(icon(SM_CXICON))
        .with_inner_size(LogicalSize::new(1400.0, 900.0))
        .with_min_inner_size(LogicalSize::new(900.0, 640.0))
        .build(&events)?;
    let themes = Themes::new(folder.clone());
    // Until one is chosen, follow Windows' light or dark setting.
    let skin = themes.skin().unwrap_or(match window.theme() {
        Theme::Dark => Skin::Charcoal,
        _ => Skin::Grey,
    });
    window.set_theme(Some(title_bar(skin)));
    let proxy = events.create_proxy();
    let (red, green, blue) = skin.background();
    let mut context = WebContext::new(Some(folder.join("webview")));
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_background_color((red, green, blue, 255))
        .with_ipc_handler(move |request| drop(proxy.send_event(request.into_body())))
        // The page is built in and never leaves for the web.
        .with_navigation_handler(|url| {
            url.starts_with("about:") || url.starts_with("data:text/html")
        })
        // F5 would reload the page and lose what is being edited.
        .with_browser_accelerator_keys(false)
        .with_html(page())
        .build(&window)?;
    let now = Instant::now();
    let mut app = App {
        themes,
        folder,
        skin,
        preview: Preview {
            leds: layout::keys().iter().filter_map(|k| led(k.name)).collect(),
            player: None,
            started: now,
            due: None,
            shown: BTreeMap::new(),
            updates: VecDeque::new(),
        },
        whole_theme: None,
        later: events.create_proxy(),
    };
    let mut status = now;
    let mut look_again = now;
    events.run(move |event, _, flow| {
        match event {
            Event::UserEvent(message) => match app.handle(&message) {
                Ok(replies) => {
                    replies.iter().for_each(|r| send(&view, r));
                    window.set_theme(Some(title_bar(app.skin)));
                }
                Err(text) => send(&view, &json!({"type": "error", "text": text})),
            },
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                let _ = app.restore();
                *flow = ControlFlow::Exit;
                return;
            }
            // Also when Windows shuts down.
            Event::LoopDestroyed => {
                let _ = app.restore();
                return;
            }
            _ => {}
        }
        let now = Instant::now();
        if window.is_minimized() {
            *flow = ControlFlow::WaitUntil(now + SECOND);
            return;
        }
        if let Some(message) = app.preview.step(now) {
            send(&view, &message);
        }
        if now >= look_again {
            look_again = now + SYNC;
            app.sync().iter().for_each(|m| send(&view, m));
        }
        if now >= status {
            status = now + SECOND;
            let rate = app.preview.rate(now);
            send(
                &view,
                &json!({"type": "status", "rate": rate, "running": service::is_running()}),
            );
        }
        *flow = ControlFlow::WaitUntil(app.preview.due.map_or(look_again, |d| d.min(look_again)));
    });
}

fn main() {
    if let Err(e) = run() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
        let text = g815::wide(&format!("The designer could not start: {e}"));
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                g815::wide("G815 Designer").as_ptr(),
                MB_ICONERROR,
            )
        };
        std::process::exit(1);
    }
}
