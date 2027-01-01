# g815

Lights and side keys for the Logitech G815 on Windows, **without G HUB**.

A small Rust program sits in the background, sets the key colors and turns
G1-G5, M1-M3 and MR into shortcuts, text, links or programs. It sleeps until
the keyboard does something: about 3 MB of private memory and no measurable
CPU time while idle.

> **Status: early.** Tested on one wired G815 (`046D:C33F`, firmware U1
> 31.02.0018) on Windows 11. Other keyboards are not supported.

## Install

Download the zip from Releases, unpack it, and run this in PowerShell from that
folder:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

It copies the programs to `%LOCALAPPDATA%\g815` and starts them at sign-in, for
your account only. No administrator rights are needed. The programs are not
code-signed, so Windows may warn about them.

Quit G HUB first: two programs setting the lights will fight. To uninstall, run
the same command with `-Remove`; your settings file is kept.

## Settings

Edit `%LOCALAPPDATA%\g815\g815.toml`. Saving applies it at once. If there is a
mistake, the last good settings stay and `g815.log` beside it says what is wrong.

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
MR = "playpause"
```

F13-F24 also work, and make good hotkeys because almost no keyboard has them.

`g815.exe`, in the same folder, has `status`, `brightness`, `test`, `stop` and
`restore`. If nothing lights up, try `g815 brightness 100`.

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

The program sends no command that writes onboard profiles or firmware. Apart from
brightness, which the keyboard may remember, unplugging the keyboard undoes every
change. It reads only the keyboard's vendor channel, which reports the side keys,
not what you type. It makes no network connections.

Limits: Windows blocks simulated keys from reaching programs that run as
administrator. Colors are static; there are no animations yet.

## Build

Needs Rust with the MSVC toolchain.

| Task | Command |
|---|---|
| Build, then install | `cargo build --release`, then `.\install.ps1` |
| Check on a real keyboard (run `g815 stop` first) | `.\check.ps1` |
| Make the release zip | `.\package.ps1` |
| List a G815's HID++ features, read-only (Python) | `python tools\hidpp_features.py` |

## Credits

The protocol was learned from the work of
[OpenRGB](https://github.com/CalcProgrammer1/OpenRGB),
[gkeys-rs](https://github.com/csutcliff/gkeys-rs),
[PeriHub](https://github.com/hex-dump/perihub) and the projects its notes cite,
including [g810-led](https://github.com/MatMoul/g810-led),
[libratbag](https://github.com/libratbag/libratbag) and
[Solaar](https://github.com/pwr-Solaar/Solaar).

MIT licensed. Not affiliated with or endorsed by Logitech. Logitech, G HUB and
LIGHTSYNC are trademarks of their owner.
