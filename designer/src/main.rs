//! Designs light themes in a window drawn by Windows' own WebView2. Themes reach
//! the keyboard through theme.toml, which g815d watches.
#![windows_subsystem = "windows"]
mod themes;

use g815::config::{MACRO_FILE, PROFILE_FILE, THEME_FILE};
use g815::keyboard::update_time;
use g815::look::{Animation, Rgb, led};
use g815::player::{Frame, Player};
use g815::{input, layout, programs, service};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tao::dpi::{LogicalSize, PhysicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::windows::{IconExtWindows, WindowBuilderExtWindows};
use tao::window::{Icon, Theme, WindowBuilder};
use themes::{Skin, Themes, to_toml};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXICON, SM_CXSMICON, SYSTEM_METRICS_INDEX,
};
use wry::{WebContext, WebView, WebViewBuilder};

const PAGE: &str = include_str!("page.html");
const SECOND: Duration = Duration::from_secs(1);
/// How often to look for edits made outside this window.
const SYNC: Duration = Duration::from_millis(250);

/// Plays what is being edited at the speed the keyboard can follow.
struct Preview {
    leds: Vec<u8>,
    player: Option<Player>,
    started: Instant,
    due: Option<Instant>,
    shown: BTreeMap<u8, Rgb>,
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
            Frame::BuiltIn(Animation { .. }) => {
                self.due = None;
                self.shown.clear();
                Some(json!({"type": "builtin"}))
            }
            Frame::Colors(colors, next) => {
                let busy = update_time(&self.shown, &colors);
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
    /// What g815d should be left with on exit.
    full: Option<String>,
}

impl App {
    fn list(&self) -> Value {
        json!({"type": "themes", "names": self.themes.list()})
    }

    /// What a file holds, for the page; a mistake in it becomes an error there.
    fn message(&self, file: &str) -> Value {
        let message = match file {
            MACRO_FILE => self
                .themes
                .macros()
                .map(|(data, keys)| json!({"type": "macros", "data": data, "keys": keys})),
            PROFILE_FILE => self
                .themes
                .profiles()
                .map(|data| json!({"type": "profiles", "data": data})),
            _ => self
                .themes
                .current()
                .map(|look| json!({"type": "theme", "look": look})),
        };
        message.unwrap_or_else(|text| json!({"type": "error", "text": text}))
    }

    /// Messages about files that something else has changed.
    fn sync(&mut self) -> Vec<Value> {
        let changes = self.themes.changes();
        let mut replies = Vec::new();
        if changes.saved_themes {
            replies.push(self.list());
        }
        let changed = |file| changes.files.contains(&file);
        let settings = changes.files.contains(&"g815.toml");
        if settings || changed(THEME_FILE) {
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
                let start =
                    json!({"type": "start", "keys": keys, "look": look, "skin": self.skin.name()});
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
                let mut table = toml::Table::new();
                table.insert(
                    "G1".into(),
                    toml::Value::try_from(&m["value"]).map_err(|e| e.to_string())?,
                );
                g815::config::Config::parse(&format!("[keys.M1]\n{table}"))?;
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
            // `look` is the whole theme, `now` the part to show: one frame, say.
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
                self.full = None;
                if m["live"] == true {
                    self.themes.apply(&text)?;
                    self.full = Some(full);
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
                    json!({"type": "loaded", "name": name, "edit": m["edit"], "look": self.themes.load(name)?}),
                ]
            }
            Some("save") => {
                self.themes.save(name, &m["look"])?;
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

fn send(view: &WebView, message: &Value) {
    // Only fails while the page is closing.
    let _ = view.evaluate_script(&format!("host({message})"));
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
        .with_html(PAGE)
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
        full: None,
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
                // Leave the whole theme playing, not the frame being edited.
                if let Some(full) = app.full.take() {
                    let _ = app.themes.apply(&full);
                }
                *flow = ControlFlow::Exit;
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
