// What is being edited, undo and redo, and sending edits to the program behind this page.

const $ = id => document.getElementById(id);
const copy = value => JSON.parse(JSON.stringify(value));
const post = message => ipc.postMessage(JSON.stringify(message));

// Makes an element with these properties and children.
function element(tag, properties = {}, ...children) {
  const made = Object.assign(document.createElement(tag), properties);
  made.append(...children);
  return made;
}

// ---- What is being edited

let keys = [];                 // every light: name, label, place, and whether it can be pressed
let theme = blankTheme();      // holds all four kinds at once, so switching tabs loses nothing
let tab = 'still';             // which kind the theme is, and so which of THEME_TABS is open
let frameIndex = 0;
let playing = false;           // the frames are playing, rather than one being edited

let macros = {list: [], keys: {}};
let macroIndex = 0;
let stepIndex = 0;
let settingsKeys = {};         // what g815.toml puts on the side keys

let profiles = [];
let profileIndex = 0;
let versionIndex = -1;         // -1 is the profile itself, called Main

let view = '';                 // 'macro' or 'profile' while that tab covers the theme
let editing = null;            // set while a profile's theme is open instead of the usual one
let live = true;               // edits also go to the keyboard
let paintColor = FIRST_PAINT_COLOR;

function blankTheme() {
  return {
    color: MISSING_COLOR,
    keys: {},
    brightness: 100,
    timeline: null,
    mode: {kind: 'waves', ...MODES.waves.set},
    animation: {kind: 'wave', ...EFFECTS.wave.set},
  };
}

// Turns a theme file into what this page edits. Files may leave things out, so the
// gaps are filled with what g815d would use.
function readTheme(look) {
  const read = {...blankTheme(), ...copy(look || {})};
  read.color = read.color.replace('#', '');
  const kind = ['timeline', 'mode', 'animation'].find(name => look?.[name]) || 'still';
  if (kind == 'mode') {
    read.mode = {...copy(MODES[read.mode.kind].set), ...read.mode};
  }
  if (kind == 'animation') {
    const defaults = {...EFFECT_DEFAULTS, color: read.color};
    for (const name in EFFECTS[read.animation.kind].set) read.animation[name] ??= defaults[name];
  }
  if (kind == 'timeline') {
    read.timeline.playback ??= 'loop';
    for (const frame of read.timeline.frames) {
      frame.color ??= MISSING_COLOR;
      frame.keys ??= {};
      frame.ms ??= 500;
      frame.curve ??= 'linear';
    }
  }
  return {theme: read, tab: kind};
}

function openTheme(look) {
  ({theme, tab} = readTheme(look));
  frameIndex = 0;
  playing = tab == 'timeline';
}

// The theme as its file holds it: only the kind that is chosen.
function themeFile() {
  const look = {color: theme.color, brightness: theme.brightness, keys: theme.keys};
  if (theme.banks) look.banks = theme.banks;
  if (tab != 'still') look[tab] = theme[tab];
  return look;
}

// What painting changes: one frame, or the whole theme.
const paintTarget = () => tab == 'timeline' ? theme.timeline.frames[frameIndex] : theme;
// The settings of the mode or effect that is chosen, and the list it was chosen from.
const motionSettings = () => theme[tab];
const motionChoices = () => tab == 'mode' ? MODES : EFFECTS;

// ---- Undo and redo

// A snapshot has one text for each file, so a file that changes on disk can be swapped
// into old snapshots without touching the others.
const snapshotParts = {
  theme: () => JSON.stringify({theme, tab, frameIndex}),
  macros: () => JSON.stringify({macros, macroIndex, stepIndex}),
  profiles: () => JSON.stringify({profiles, profileIndex, versionIndex}),
};
const snapshotOf = part => snapshotParts[part]();
const snapshot = () => ({
  theme: snapshotOf('theme'),
  macros: snapshotOf('macros'),
  profiles: snapshotOf('profiles'),
});
const sameSnapshot = (a, b) => a.theme == b.theme && a.macros == b.macros && a.profiles == b.profiles;

let past = [];
let future = [];
let settled = snapshot();      // how everything was after the last finished edit

// Ends an edit. Dragging a slider or painting a line is one undo step, not many.
function settle() {
  const now = snapshot();
  if (sameSnapshot(now, settled)) return;
  past.push(settled);
  if (past.length > 200) past.shift();
  future = [];
  settled = now;
  drawUndoButtons();
}

function forgetUndo() {
  past = [];
  future = [];
  settled = snapshot();
}

// Call this after reading a file. Its contents replace that part of every snapshot, so
// undo never takes back what was not edited here. Steps left with no change are dropped.
function makeBaseline(part) {
  const loaded = snapshotOf(part);
  for (const old of [settled, ...past, ...future]) old[part] = loaded;
  const dropRepeats = list => {
    // The last one is next to `settled`, so compare from there outwards.
    const kept = [];
    for (let i = list.length - 1, nearer = settled; i >= 0; i--) {
      if (sameSnapshot(list[i], nearer)) continue;
      nearer = list[i];
      kept.unshift(list[i]);
    }
    return kept;
  };
  past = dropRepeats(past);
  future = dropRepeats(future);
  drawUndoButtons();
}

function restoreSnapshot(from, to) {
  if (!from.length) return;
  to.push(settled);
  settled = from.pop();
  ({theme, tab, frameIndex} = JSON.parse(settled.theme));
  ({macros, macroIndex, stepIndex} = JSON.parse(settled.macros));
  ({profiles, profileIndex, versionIndex} = JSON.parse(settled.profiles));
  playing = false;
  stopShowingSlowly();
  draw();
  show();
  saveMacros();
  saveProfiles();
}
// A recording that is still running becomes an edit first.
function undo() {
  finishRecording();
  restoreSnapshot(past, future);
}
function redo() {
  finishRecording();
  restoreSnapshot(future, past);
}

// ---- Making edits

// Every finished change to the theme goes through here.
function editTheme(change) {
  change();
  draw();
  show();
  settle();
}

// Every change to macros or profiles goes through here. They are saved at once.
function editMacrosOrProfiles(change) {
  finishRecording();
  stopShowingSlowly();
  change();
  draw();
  settle();
  saveMacros();
  saveProfiles();
}

// The first name that is free: "Macro 1" becomes "Macro 2", and "Dash" becomes "Dash 2".
function freeName(wanted, taken) {
  const used = new Set(taken.map(name => name.toLowerCase()));
  const [, words, digits] = /^(.*?)(?: (\d+))?$/.exec(wanted);
  let name = wanted;
  for (let number = +(digits || 1) + 1; used.has(name.toLowerCase()); number++) name = `${words} ${number}`;
  return name;
}

// ---- Showing the theme

let showTimer = 0;
let restartPreview = false;    // play from the beginning, even if nothing changed
let writeTheme = false;        // the user did something since the last message
let themeOnDisk = '';          // the theme as last read from disk or written there

// Sends the theme to the preview, and to the keyboard if it is live. Waits a moment
// first, so dragging sends at most 20 a second. `write: false` is for a theme that was
// only loaded: its file must stay as its author wrote it.
function show({write = true} = {}) {
  writeTheme ||= write;
  showTimer ||= setTimeout(sendTheme, 50);
}

function sendTheme() {
  const look = themeFile();
  const oneFrame = !view && tab == 'timeline' && !playing;
  let now = look;
  if (oneFrame) {
    const {color, keys} = paintTarget();
    now = {color, keys, brightness: theme.brightness};
  }
  post({
    do: 'show',
    look: editing ? editing.look : look,   // what stays when this window closes
    now,                                   // what to show meanwhile
    live,
    restart: restartPreview,
    write: writeTheme,
  });
  if (writeTheme && live) themeOnDisk = comparable(now);
  showTimer = 0;
  restartPreview = false;
  writeTheme = false;
  if (view == 'profile') previewProfile(true);
}

// The same text for the same theme, however its file is written.
function comparable(look) {
  const sorted = (_, value) => value && typeof value == 'object' && !Array.isArray(value)
    ? Object.fromEntries(Object.entries(value).sort(([a], [b]) => a < b ? -1 : 1))
    : value;
  const read = readTheme(look);
  return JSON.stringify([read.theme, read.tab], sorted);
}

// ---- Saving

// The last save of each theme, in case the program asks whether to replace a file.
const sentSaves = new Map();

function saveTheme(message) {
  sentSaves.set(message.name, message);
  post({do: 'save', ...message});
}

// Tells the user what went wrong, for a while.
let errorTimer = 0;
function showError(text) {
  $('error').textContent = text;
  clearTimeout(errorTimer);
  errorTimer = setTimeout(() => $('error').textContent = '', 8000);
}
