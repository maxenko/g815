# Configuring g815 by hand or with an AI agent

Everything g815 does is set by plain TOML files in this folder. Saving a file
applies it at once: `g815d` and an open G815 Designer window both notice. Edit only
what you need, keep the rest, then run `g815.exe check` in this folder. It prints
what is wrong or ignored, or `All settings are fine`. Until a mistake is fixed, the
last good settings stay in use, or the built-in ones if `g815d` has just started. A
mistake in a saved theme only costs the profiles that use it: they show the usual theme.

| File | What it sets |
|---|---|
| `g815.toml` | Simple side-key shortcuts, and the colors used when there is no `theme.toml` |
| `theme.toml` | The usual theme. Replaces `[lights]` in `g815.toml` |
| `themes/<name>.toml` | Saved themes, in the same format as `theme.toml` |
| `macros.toml` | Timed key sequences and the side keys they are on |
| `profiles.toml` | Themes and side keys that go with a program |

Files that do not exist yet can be created. The designer rewrites `theme.toml`,
`macros.toml` and `profiles.toml` when something is changed in it, so comments in
those three do not last. `designer.txt`, `webview` and `g815.log` are not settings, and
`keyboard-backup.bin` must be kept: it is the only copy of what the keyboard came with.
`g815.exe save` writes to the keyboard's own memory, so only run it if the user asks.

## Side keys: g815.toml

The side keys are `G1` to `G5` and `MR`. `M1`, `M2` and `M3` pick a bank, and each
bank has its own actions. `[keys.all]` applies where a bank has no entry.

```toml
# file: g815.toml
[lights]
color = "e5ff00"

[keys]
hold_ms = 350                         # how long a press must last for a _hold action

[keys.all]
MR = { theme = "next" }               # go to the next saved theme
MR_hold = { theme = "previous" }      # a second action, when held

[keys.M1]
G1 = "ctrl+shift+t"                   # keys, down for as long as G1 is
G2 = { text = "hello" }               # type text
G3 = { open = "https://example.com" } # a link, file or folder
G4 = { run = ["notepad.exe"] }        # a program and its arguments
G5 = ["ctrl+c", { wait = 100 }, { text = "x" }]   # one after another
```

`{ theme = "next" }` and `{ theme = "previous" }` copy a file from `themes` over
`theme.toml`, in alphabetical order. A theme that is not in `themes` yet is first kept
there as `Unsaved`, replacing the last one kept that way.

## Themes: theme.toml and themes/

Colors are `RRGGBB`. `color` is every light (white if left out), `[keys]` sets single ones over it, and
`brightness` is 0 to 100.

```toml
# file: theme.toml
color = "0a0a10"
brightness = 100
[keys]
w = "ff0000"
esc = "ffffff"
[banks]                               # G1 to G5 while that bank is on
M1 = "00a0ff"
```

Add at most one of these three to make it move.

```toml
# file: themes/Keyboard effect.toml
# Played by the keyboard itself. kind: breathing, cycle, wave, ripple.
# direction (wave only): horizontal, horizontal-reverse, vertical,
# vertical-reverse, out, in. breathing and ripple also take a color.
# period_ms: 50 to 60000.
animation = { kind = "wave", period_ms = 4000, direction = "horizontal" }
```

```toml
# file: themes/Mode.toml
# kind is one of these. Most take color1 and color2; chaos, fireworks and
# screen do not.
#   waves      direction: up, down, both. period_ms: one whole wave
#   chaos      whole = true gives all keys the same color. period_ms: the average time
#              between changes of a key, at least 2500, or 1500 with whole
#   battle     color1 is the left army
#   zombies    color1 is the survivor, color3 the bullets. zombie_speed: 5 to 100
#              percent of the survivor's speed. Any key pressed gets a bullet
#   bounce     color1 is the bouncing key
#   asteroids  color1 is the ship, color3 its shots. period_ms: how long a rock takes
#              to cross a key, 100 to 2000
#   fireworks  colors = ["ff0000", "ffb000"] is a list of up to 12; leave it out for
#              random ones. period_ms: the average time between bursts, at least 200
#   waterfall  color1 is the drops, color2 their trails. direction: down (default) or
#              up. trail: 0 to 8 keys long. period_ms: how long a drop takes to cross a
#              key, 30 to 2000
#   bombs      color1 is the bombs, color2 the explosions; random = true for random
#              colors. period_ms: the average time between bombs, at least 200
#   screen     the colors of the main display. period_ms: how long a change takes to
#              come through
# period_ms is one step of the others. Where no limits are given it is 20 to 60000.
mode = { kind = "battle", color1 = "0050ff", color2 = "ff3000", period_ms = 80 }
```

```toml
# file: themes/Frames.toml
# 1 to 200 frames. ms is the time until the next one, 20 to 60000. curve is how it
# gets there: linear, ease-in, ease-out, ease-in-out, hold, or four numbers as in CSS
# cubic-bezier, with the second and fourth from -2 to 3. playback: loop, ping-pong, once.
[timeline]
playback = "loop"
[[timeline.frames]]
color = "ff0000"
ms = 800
curve = "ease-in-out"
[[timeline.frames]]
color = "000000"
keys = { space = "ffffff" }
ms = 400
curve = [0.3, 1.5, 0.6, 1.0]
```

The keyboard takes one lighting command every 6 ms, for 4 keys of any colors or more
keys that share one. Few colors, or few keys changing at once, look smoothest.

## Timed sequences: macros.toml

Each step is the keys that are down and for how long. Keys in two steps running stay
down in between. A step without `keys` is a pause. `repeat` is `once`, `held` (while
the side key is down) or `toggle` (until it is pressed again). `jitter` makes each
step up to that many percent longer or shorter, differently every time, and is at most
90. A macro has 1 to 500 steps, each of 5 to 60000 ms. A game at 60 frames a second
needs steps of at least 17 ms.

```toml
# file: macros.toml
[macros."Quarter circle"]
repeat = "once"
jitter = 0
steps = [
  { keys = "down", ms = 17 },
  { keys = "down+right", ms = 17 },
  { keys = "right", ms = 17 },
  { keys = "right+u", ms = 50 },
]

[keys.M1]                             # replaces what g815.toml has on G5
G5 = "Quarter circle"
```

## Programs: profiles.toml

A profile is on while its program is the window in front, or for as long as the
program runs if `background` is true. `program` is a file name, without a folder.
`theme` is the name of a file in `themes`, without `.toml`; the designer only shows
names without dots. `keys` takes the same actions as `g815.toml`, and also the name of a macro (looked up first). Other
side keys work as usual. Setting a key replaces its usual `_hold` action too.

A profile can have `versions`, such as one per character. `default` names the one in
use; without it the profile itself is. A version only needs what differs: a missing
`theme` or side key comes from the profile. To switch versions, change `default`.

```toml
# file: profiles.toml
[[profiles]]
name = "My game"
program = "game.exe"
theme = "Mode"
background = false
default = "Mage"
[profiles.keys.M1]
G1 = "Quarter circle"                 # a macro
G3 = "ctrl+1"                         # a shortcut

[[profiles.versions]]                 # belongs to the profile above it
name = "Mage"
theme = "Frames"
[profiles.versions.keys.M1]
G2 = "Quarter circle"
```

## Names

Keys that can be pressed: `a` to `z`, `0` to `9`, `f1` to `f24`, `ctrl`, `shift`,
`alt`, `win`, `lctrl`, `rctrl`, `lshift`, `rshift`, `lalt`, `ralt`, `lwin`, `enter`,
`tab`, `esc`, `space`, `backspace`, `delete`, `insert`, `home`, `end`, `pageup`,
`pagedown`, `left`, `right`, `up`, `down`, `printscreen`, `pause`, `menu`,
`capslock`, `numlock`, `scrolllock`, `grave`, `minus`, `equals`, `lbracket`,
`rbracket`, `backslash`, `semicolon`, `quote`, `comma`, `period`, `slash`, `num0` to
`num9`, `num_dot`, `num_plus`, `num_minus`, `num_star`, `num_slash`, `playpause`,
`next`, `previous`, `stop`, `mute`, `volumeup`, `volumedown`. Join them with `+`.

Lights: the same names where the G815 has such a key, except that `ctrl`, `shift`,
`alt` and `win` need their side (`lctrl`, `rctrl`), play is `play`, and there are
also `g1` to `g5`, `logo`, `brightness`, `num_enter` and `rwin` (the Fn key).
