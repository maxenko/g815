// Lists that never change: tabs, light modes, effects, key groups, motions and key names.
// The other scripts read them, so this one goes first.

// The tabs that edit a theme. Each is named after the part of the theme file it fills.
const THEME_TABS = {still: 'Keys', timeline: 'Frames', mode: 'Modes', animation: 'Effects'};
// These two edit files of their own.
const OTHER_TABS = {macro: 'Macros', profile: 'Profiles'};

// What the Modes tab offers. For each mode:
//   a, b, c     what its colors are for; without a name there is no such color
//   palette     it takes a list of colors, where an empty one means random
//   random      its colors can be random instead
//   trail       it has trails of a length that can be set
//   dirs        the directions it can go in
//   fast, slow  the two ends of the speed slider, in ms
//   set         its settings when they are not given, the same as in src/modes/mod.rs
const MODES = {
  waves: {
    name: 'Color waves',
    about: 'Two colors roll across the rows.',
    a: 'First color',
    b: 'Second color',
    dirs: {up: 'Up', down: 'Down', both: 'From the middle, both ways'},
    fast: 800,
    slow: 12000,
    set: {color1: 'ff2000', color2: '0040ff', period_ms: 3000, direction: 'up'},
  },
  chaos: {
    name: 'Random chaos',
    about: 'Random colors everywhere. Each key fades out and back in with a new color in its own ' +
      'time, or the whole keyboard fades as one.',
    whole: true,
    fast: 2500,
    slow: 15000,
    set: {period_ms: 4000, whole: false},
  },
  battle: {
    name: 'Two armies',
    about: 'The armies march in from both sides, collide and fight until one holds the whole ' +
      'keyboard. Then a new war starts.',
    a: 'Left army',
    b: 'Right army',
    fast: 40,
    slow: 400,
    set: {color1: '0050ff', color2: 'ff3000', period_ms: 80},
  },
  zombies: {
    name: 'Zombie chase',
    about: 'One survivor runs from more and more zombies. Press any key to drop a bullet there: the ' +
      'survivor fetches it and shoots the closest zombie. Click a key above to try it in the preview.',
    a: 'Survivor',
    b: 'Zombies',
    c: 'Bullets',
    chase: true,
    fast: 60,
    slow: 600,
    set: {color1: 'ffffff', color2: 'ff0000', color3: 'ffa000', period_ms: 140, zombie_speed: 25},
  },
  bounce: {
    name: 'Bouncing key',
    about: 'One lit key bounces around the keyboard.',
    a: 'Bouncing key',
    b: 'Other keys',
    fast: 30,
    slow: 500,
    set: {color1: 'e5ff00', color2: '2000a0', period_ms: 70},
  },
  asteroids: {
    name: 'Asteroids',
    about: 'A spaceship dodges asteroids that drift in from every side, and fires up to once a ' +
      'second. Big ones break in two. It plays by itself and gets harder until the ship is hit. ' +
      'Then a new game starts.',
    a: 'Ship',
    b: 'Asteroids',
    c: 'Shots',
    fast: 120,
    slow: 1200,
    set: {color1: 'ffffff', color2: 'c07800', color3: '0050ff', period_ms: 350},
  },
  fireworks: {
    name: 'Fireworks',
    about: 'Rings, blooms, stars and sparks burst on a black sky, in random colors or your own.',
    palette: true,
    fast: 250,
    slow: 4000,
    set: {colors: [], period_ms: 700},
  },
  waterfall: {
    name: 'Waterfall',
    about: 'Drops fall from the top or rise from the bottom, with a trail as long as you like.',
    a: 'Drops',
    b: 'Trails',
    dirs: {down: 'From the top', up: 'From the bottom'},
    trail: true,
    fast: 40,
    slow: 800,
    set: {color1: 'c0f0ff', color2: '0050ff', period_ms: 130, direction: 'down', trail: 3},
  },
  bombs: {
    name: 'Bombs',
    about: 'Bombs fall and explode, and the bits fly off with trails that fade.',
    a: 'Bombs',
    b: 'Explosions',
    random: true,
    fast: 300,
    slow: 5000,
    set: {color1: 'ffffff', color2: 'ff4000', period_ms: 900, random: false},
  },
  screen: {
    name: 'Screen colors',
    about: 'The keys glow in the colors of your main display. Only a tiny, blurred picture of it ' +
      'is used, and nothing is kept or sent. Protected films stay black.',
    fast: 60,
    slow: 2500,
    set: {period_ms: 300},
  },
};

// What the Effects tab offers, described the same way. Here `set` is only a good start:
// a file that leaves something out gets EFFECT_DEFAULTS.
const EFFECTS = {
  breathing: {
    name: 'Breathing',
    about: 'One color fades in and out.',
    a: 'Color',
    fast: 1000,
    slow: 20000,
    set: {color: 'e5ff00', period_ms: 4000},
  },
  cycle: {
    name: 'Color cycle',
    about: 'The whole keyboard moves through the rainbow.',
    fast: 1000,
    slow: 20000,
    set: {period_ms: 8000},
  },
  wave: {
    name: 'Rainbow wave',
    about: 'A rainbow runs across the keys. The logo cycles colors.',
    dirs: {
      horizontal: 'Right',
      'horizontal-reverse': 'Left',
      vertical: 'Down',
      'vertical-reverse': 'Up',
      out: 'Outward',
      in: 'Inward',
    },
    fast: 1000,
    slow: 20000,
    set: {period_ms: 4000, direction: 'horizontal'},
  },
  ripple: {
    name: 'Ripple',
    about: 'Each key press sends out a ring of color. Try it on the keyboard.',
    a: 'Color',
    fast: 50,
    slow: 500,
    set: {color: 'e5ff00', period_ms: 100},
  },
};
// The same as in look.rs. A missing color is the theme's own color.
const EFFECT_DEFAULTS = {period_ms: 4000, direction: 'horizontal'};

// What a theme file means when it does not name a color.
const MISSING_COLOR = 'ffffff';
const FIRST_PAINT_COLOR = 'e5ff00';
const SWATCHES = ('e5ff00 ffffff ff0000 ff6000 ffb000 00ff00 00ffb0 00c0ff 0040ff 8000ff ff00c0 ' +
  '000000').split(' ');

// What the fireworks start with when they stop being random.
const FIRST_PALETTE = ['ff2000', 'ffb000', '00c0ff', 'ff00c0'];
const MOST_COLORS = 12;

// Keys that can be painted together.
const GROUPS = {
  'Letters': 'q w e r t y u i o p a s d f g h j k l z x c v b n m',
  'WASD': 'w a s d',
  'Numbers': '1 2 3 4 5 6 7 8 9 0',
  'Arrows': 'up down left right',
  'F keys': 'f1 f2 f3 f4 f5 f6 f7 f8 f9 f10 f11 f12',
  'G keys': 'g1 g2 g3 g4 g5',
  'Number pad': 'numlock num_slash num_star num_minus num_plus num_enter ' +
    'num0 num1 num2 num3 num4 num5 num6 num7 num8 num9 num_dot',
  'Modifiers': 'lshift rshift lctrl rctrl lalt ralt lwin rwin menu tab capslock enter backspace',
  'Media keys': 'previous play next mute brightness',
  'Navigation': 'insert home pageup delete end pagedown',
  'Logo': 'logo',
};

// The named curves as the two handles of a CSS cubic-bezier: x1, y1, x2, y2.
const CURVES = {
  'linear': [0, 0, 1, 1],
  'ease-in': [.42, 0, 1, 1],
  'ease-out': [0, 0, .58, 1],
  'ease-in-out': [.42, 0, .58, 1],
};
const CURVE_BUTTONS = {
  'Linear': 'linear',
  'Ease in': 'ease-in',
  'Ease out': 'ease-out',
  'Ease in and out': 'ease-in-out',
  'Overshoot': [.34, 1.5, .64, 1],
  'Hold, then jump': 'hold',
};

const SIDE_KEYS = ['G1', 'G2', 'G3', 'G4', 'G5', 'MR'];
const BANKS = ['M1', 'M2', 'M3'];

// Short captions for macro steps, where the key's own label would be unclear.
const SHORT_LABELS = {left: '←', right: '→', up: '↑', down: '↓', space: 'Space', enter: '⏎'};

// Fighting-game motions in number pad notation: 6 is towards the opponent, 2 is down, and so on.
const MOTIONS = {
  'Full circle (360)': '63214789',
  'Full circle, other way': '41236987',
  'Two circles (720)': '6321478963214789',
  'Quarter circle forward': '236',
  'Quarter circle back': '214',
  'Half circle forward': '41236',
  'Half circle back': '63214',
  'Dragon punch': '623',
  'Two quarter circles': '236236',
  'Dash': '656',
};
// Just over one frame at 60 a second, so a game sees every direction.
const MOTION_STEP_MS = 17;

// Dota 2's default keys: abilities, ultimate, items, control groups, attack, orders, hero.
const DOTA_COLORS = {
  'q w e d f': '00a0ff',
  'r': 'ffb000',
  'z x c v b n': '00ff40',
  '1 2 3 4 5': '8000ff',
  'a': 'ff0000',
  's h m': 'ffffff',
  'f1': 'e5ff00',
};
const DOTA_THEME = {color: '0a0a10', brightness: 100, keys: {}};
for (const [names, color] of Object.entries(DOTA_COLORS)) {
  for (const name of names.split(' ')) DOTA_THEME.keys[name] = color;
}
// Profiles that come with a theme of their own.
const READY_PROFILES = {'Dota 2': {program: 'dota2.exe', look: DOTA_THEME}};

// The browser's names for keys, turned into ours. Left and right Shift and the like differ.
const KEY_CODES = {
  Space: 'space', Enter: 'enter', Escape: 'esc', Backspace: 'backspace', Tab: 'tab',
  CapsLock: 'capslock', Minus: 'minus', Equal: 'equals', BracketLeft: 'lbracket',
  BracketRight: 'rbracket', Backslash: 'backslash', Semicolon: 'semicolon', Quote: 'quote',
  Backquote: 'grave', Comma: 'comma', Period: 'period', Slash: 'slash', ShiftLeft: 'lshift',
  ShiftRight: 'rshift', ControlLeft: 'lctrl', ControlRight: 'rctrl', AltLeft: 'lalt',
  AltRight: 'ralt', ContextMenu: 'menu', Insert: 'insert', Delete: 'delete', Home: 'home',
  End: 'end', PageUp: 'pageup', PageDown: 'pagedown', NumLock: 'numlock', ScrollLock: 'scrolllock',
  Pause: 'pause', PrintScreen: 'printscreen', NumpadAdd: 'num_plus', NumpadSubtract: 'num_minus',
  NumpadMultiply: 'num_star', NumpadDivide: 'num_slash', NumpadDecimal: 'num_dot',
  NumpadEnter: 'enter',
};
// Our name for a key the browser reports, or null for a key that cannot be used.
function keyNameOf(code) {
  if (KEY_CODES[code]) return KEY_CODES[code];
  if (/^Key[A-Z]$/.test(code)) return code.slice(3).toLowerCase();
  if (/^Digit\d$/.test(code)) return code.slice(5);
  if (/^Numpad\d$/.test(code)) return 'num' + code.slice(6);
  if (/^Arrow/.test(code)) return code.slice(5).toLowerCase();
  if (/^F\d+$/.test(code)) return code.toLowerCase();
  return null;
}

// The wordmark: four letters made of keycaps, each three wide and five high.
const WORDMARK = ['111100101101111', '111101111101111', '010110010010111', '111100111001111'];
