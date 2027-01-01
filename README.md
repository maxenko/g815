# g815

Lights and side keys for the Logitech G815 on Windows, **without G HUB**.

A small Rust program sits in the background, sets the key colors and turns
G1-G5, M1-M3 and MR into shortcuts, text, links or programs. It sleeps until
the keyboard does something: about 3 MB of private memory and no measurable
CPU time while idle, 1 to 2% of one core while it plays an animation, and about 5%
while it follows the colors of a large screen.

**G815 Designer**, a separate window, paints keys, makes animations and
builds timed key sequences for the side keys.

![G815 Designer painting a theme key by key](docs/images/keys.png)

> **Status: early.** Tested on one wired G815 (`046D:C33F`, firmware U1
> 31.02.0018) with the US layout, on Windows 11. Other keyboards are not supported.
> Keys that only other layouts have cannot be painted one by one yet.

## Install

Download `g815-<version>-setup.exe` from
[Releases](https://github.com/maxenko/g815/releases/latest) and run it. It installs to
`%LOCALAPPDATA%\g815` and starts at sign-in, for your account only. No administrator
rights are needed. The programs are not code-signed, so Windows may warn about them.

Quit G HUB first: two programs setting the lights will fight. Uninstall it like any
other program, in Windows Settings. Updating and uninstalling keep your settings, themes
and macros.

There is also a zip with the same programs. Unpack it and run this in PowerShell from
that folder, or with `-Remove` to uninstall:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

## Designer

Open **G815 Designer** from the Start menu. Edits show on the keyboard as you
make them.

| Tab | What it does |
|---|---|
| Keys | Click or drag to paint keys |
| Frames | Frame-by-frame animation. Each frame blends into the next along a curve you can shape |
| Modes | Color waves, random chaos, two armies fighting, a zombie chase, a bouncing key, a game of Asteroids, fireworks, a waterfall, falling bombs, the colors of your screen |
| Effects | The keyboard's own breathing, color cycle, rainbow wave and ripple |
| Macros | Key sequences for the side keys, built step by step or recorded |
| Profiles | A theme and side keys for a program, such as a game |

| | |
|---|---|
| ![Frames: an animation drawn frame by frame](docs/images/frames.png) | ![Modes: a game of Asteroids on the keys](docs/images/asteroids.png) |
| ![Macros: a full circle, step by step](docs/images/macros.png) | ![Profiles: a theme and side keys for a game](docs/images/profiles.png) |

In the zombie chase, pressing a key drops a bullet there. The survivor fetches it and
shoots the closest zombie. `g815d` listens for key presses only while the chase is
playing, and never stores or logs them.

The keyboard takes about 6 ms per lighting command, and one command covers 4 keys
of any colors or more that share one. Only keys that changed are sent. Changes to
a few keys or a few colors look smooth; giving every key a new color at once tops out
near 5 times a second. The preview runs at the keyboard's pace.

Frames and Modes are played by `g815d`, so they stop if it does. Saved themes are
in `%LOCALAPPDATA%\g815\themes`, and the active one is `theme.toml` beside
`g815.toml`, where it replaces `[lights]`. The designer uses the WebView2 runtime
that comes with Windows 11.

### Flipping through themes

Tap MR for your next saved theme, and hold it for the previous one. They come in
alphabetical order, and a few are there to start with. A theme you have not saved is kept
as *Unsaved* first. Any side key can do this.

### Macros

Each step is a set of keys and how long they are down. Keys that two steps share
stay down in between, so directions roll into each other as they do by hand: a
full circle, a quarter circle and others are ready to add. A macro plays once,
while its side key is held, or until it is pressed again. Steps land within about
half a millisecond; **Jitter** makes each one a random amount longer or shorter.

Macros are saved in `macros.toml` beside `g815.toml` and replace what that file
puts on the same side keys. By hand, the same thing looks like this:

```toml
[keys.M1]
G1 = { repeat = "once", jitter = 10, steps = [
  { keys = "down", ms = 17 }, { keys = "down+right", ms = 17 },
  { keys = "right", ms = 17 }, { keys = "right+p", ms = 50 } ] }
```

Some online games and tournaments ban macros, and Windows marks these key presses
as coming from software. Check the rules first.

### Profiles

A profile turns on when its program is the window in front, and the usual theme and
side keys return when you switch away. It can also stay on while the program runs in
the background. A profile can have versions, such as one per character, that change
only the colors and side keys that differ; one of them is the default. Side keys take
shortcuts, text, links and macros. A Dota 2 profile for the game's default keys is
ready to add.

Windows tells `g815d` when another window comes to the front, and the program's name
comes from the system's process list. No program is opened, read or changed.

### Save to keyboard

The G815 has 4 KB of memory of its own, which it uses whenever `g815d` is not running:
at the sign-in screen, say, or on another computer. **Save to keyboard** in the designer
stores a simple version of your usual theme and side keys there: one color or one of the
keyboard's own effects, and the G1 to G5 shortcuts of each bank. It shows what will be
stored first. Painted keys, animations, text and macros need `g815d`.

Before the first save, all of that memory is copied to `keyboard-backup.bin` beside the
settings. Every write is read back and checked, and **Put the original back** undoes it.
This memory wears out after many writes, so it is meant for now and then.

### Editing the files

Settings, themes, macros and profiles are plain TOML files. An open designer shows
changes to them within about half a second and does not overwrite them. The format is
described in [AGENTS.md](https://github.com/maxenko/g815/blob/main/docs/AGENTS.md),
which is also installed beside the files, so an AI agent can set things up too. `g815.exe check` looks for mistakes.

## Settings

Edit `%LOCALAPPDATA%\g815\g815.toml`. Saving applies it at once. If there is a
mistake, the last good settings stay and `g815.log` beside it says what is wrong. If
`g815d` starts with a mistake in the file, it uses the built-in settings instead.

```toml
[lights]
color = "e5ff00"                # every key
[lights.keys]
esc = "ff0000"                  # single keys
[lights.banks]
M1 = "00a0ff"                   # G1-G5 while bank M1 is selected

[keys.M1]                       # M1-M3 switch banks
G1 = "ctrl+c"                   # with no _hold action, held as long as you hold G1
G2 = { text = "Thanks!" }
G2_hold = "ctrl+shift+c"        # a second action when held
G3 = { open = "https://example.com" }
G4 = { run = ["notepad.exe"] }
G5 = ["ctrl+a", { wait = 50 }, "ctrl+c"]

[keys.all]                      # used where a bank has no entry
MR = { theme = "next" }
MR_hold = { theme = "previous" } # when held down
```

F13-F24 also work, and make good hotkeys because almost no keyboard has them.

`g815.exe`, in the same folder, has `status`, `brightness`, `check`, `theme`, `save`, `test`,
`stop` and `restore`. If nothing lights up, try `g815 brightness 100`.

## If something else changes the colors

Turn off **Settings > Personalization > Dynamic Lighting** in Windows. Logitech's
LampArray driver is what connects it to the keyboard. `switch-driver.ps1` can
replace that driver with Windows' standard one:

- It asks for administrator rights, and the keyboard drops out for a few seconds.
  Windows may need a restart.
- It backs the driver up to `driver-backup` first. Keep that folder:
  `switch-driver.ps1 -Restore` needs it. **Restoring has not been tested yet.**
- It removes the driver for **every** Logitech device on the PC, so Dynamic
  Lighting stops working on those too.
- Windows Update may install the driver again.

## Is it safe?

The program never touches the firmware, and writes to the keyboard's memory only when
you use **Save to keyboard**. Apart from that and brightness, which the keyboard may
remember, unplugging the keyboard undoes every change. It reads the keyboard's vendor channel, which reports the side keys, not what
you type. The one exception is the zombie chase: while that is playing, `g815d` also
sees which keys are pressed, on any keyboard, and it neither stores nor logs them.
While the screen mode is playing, `g815d` and the designer look at your main display,
as a picture of 48 by 15 dots that is never stored.
g815 makes no network connections of its own, and the designer's page is built in and
cannot load anything from the web.

Side keys do nothing while the PC is locked.

Limits: Windows blocks simulated keys from reaching programs that run as
administrator. If such a window comes to the front while a side key holds down Ctrl,
say, Ctrl can seem stuck until you tap it. Key-press effects other than Ripple are not available.

## How it works

There are three programs, and they only meet in the settings files:

```mermaid
flowchart LR
    designer["G815 Designer"] <--> files[("TOML files")]
    you["You, or an AI agent"] <--> files
    files --> g815d["g815d, in the background"]
    g815d <--> keyboard["G815 keyboard"]
    g815d --> windows["Keys, text and programs"]
    g815["g815, for the command line"] <--> keyboard
```

- **`g815d`** is the only one that sets the lights. It takes control from the profile
  stored in the keyboard, then sleeps until a side key, a changed file, the next
  frame of an animation or another window in front wakes it. When it stops, it hands
  control back.
- **G815 Designer** edits the files, and `g815d` notices. It only talks to the keyboard
  itself for **Save to keyboard**. Its preview uses the same code, at the same pace, so it shows what the
  keyboard will.
- **`g815`** checks the files, shows what the keyboard is doing, sets its brightness
  and stops `g815d`.

The keyboard is driven over HID++, Logitech's own protocol, through the ordinary
Windows driver. Nothing runs as administrator, and no driver is installed.

### The code

Everything but the window is in `src`, each part with a comment at the top on what it
does. Modules only use those below them in this table.

| Module | What it does |
|---|---|
| `service` | The background loop that ties the rest together |
| `session` | Turns side-key presses into taps, holds and banks |
| `config`, `profiles` | Read the settings files |
| `player` | Decides which colors to show now |
| `onboard` | Save to keyboard: what the G815 does by itself |
| `keyboard`, `hid` | What the G815 understands; the USB channel to it |
| `look` | Reads a theme |
| `timeline`, `modes/` | Frame-by-frame animation; the light shows, one file each |
| `actions`, `macros`, `input` | What side keys do; timed sequences; sending keys to Windows |
| `saved` | The saved themes, and flipping through them |
| `programs`, `presses`, `screen` | Which program is in front; key presses, for the zombie chase; the colors of the display |
| `board`, `layout`, `values`, `random` | Where the keys are and which touch; colors, names and numbers; chance |

`designer/src` is the window. `main.rs` passes messages between the page and the
files, `themes.rs` reads and writes them without ever overwriting someone else's
edit, and `page/` is the page itself: plain HTML, CSS and JavaScript, built into the
program.

**To add a light show**, start at the top of [src/modes/mod.rs](src/modes/mod.rs).
**To add something side keys can do**, start at [src/actions.rs](src/actions.rs).

## Build

Needs Rust 1.92 or later with the MSVC toolchain, and the Windows SDK, which comes
with Visual Studio's C++ build tools.

| Task | Command |
|---|---|
| Build, then install | `cargo build --release --workspace`, then `.\install.ps1` |
| Test, without a keyboard | `cargo test --workspace` |
| Check on a real keyboard (run `g815 stop` first) | `.\check.ps1` |
| Make the release zip, and the installer if Inno Setup 6 is there | `.\package.ps1` |
| Draw the icon again (Python, Pillow) | `python tools\icon.py` |
| List a G815's HID++ features, read-only (Python) | `python tools\hidpp_features.py` |

## Credits

Logitech has published parts of its HID++ protocol, but we know of no guide to the G815.
g815 exists because the people behind these projects worked it out and shared it:

| Project | What we learned from it | License |
|---|---|---|
| [OpenRGB](https://github.com/CalcProgrammer1/OpenRGB) | The G815's lights and their numbers, and how to color them one by one | GPL-2.0 |
| [gkeys-rs](https://github.com/csutcliff/gkeys-rs) | How G1 to G5, M1 to M3 and MR report to the PC | GPL-3.0 |
| [PeriHub](https://github.com/hex-dump/perihub) | Its [lighting notes](https://github.com/hex-dump/perihub/blob/main/docs/protocols/logitech-keyboard-lighting.md): effects, brightness, and taking and handing back control | MIT |
| [g810-led](https://github.com/MatMoul/g810-led) | The settings of the keyboard's own effects, and the numbers of its media keys | GPL-3.0 |
| [libratbag](https://github.com/libratbag/libratbag) | How profiles are stored in the keyboard and written to it | MIT |

PeriHub's notes build on others in turn, among them
[Solaar](https://github.com/pwr-Solaar/Solaar),
[logirgb](https://github.com/mevdschee/logirgb) and
[logi-ghub-linux](https://github.com/theo-antonescu/logi-ghub-linux).

These projects were read to understand the keyboard, and what they say was checked on a
real one. The code here was written for g815 and is not taken from them. If you think
something is missing or credited wrongly, please
[open an issue](https://github.com/maxenko/g815/issues).

The look of the designer is a bow to the work of The Designers Republic. The Asteroids
mode is a bow to Atari's arcade game of 1979. The libraries that are built into the
programs are listed with their licenses in `THIRD-PARTY-LICENSES.txt`, which comes with
every release.

g815 is MIT licensed. It is not affiliated with or endorsed by Logitech, Atari, The
Designers Republic or the projects above. Logitech, G HUB and LIGHTSYNC are trademarks
of Logitech, and Asteroids is a trademark of Atari.
