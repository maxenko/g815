// The keyboard picture and the four tabs that edit a theme: Keys, Frames, Modes, Effects.
// Also `draw`, which brings every control in line with what is being edited.

const hexColor = color => '#' + color.replace('#', '').toLowerCase();
const timeText = ms => ms < 1000 ? ms + ' ms' : (ms / 1000).toFixed(1) + ' s';
const showBeside = (id, text) => $(id).nextElementSibling.textContent = text;
const isPaintingTab = () => !view && (tab == 'still' || tab == 'timeline');
const isChasing = () => !view && tab == 'mode' && theme.mode.kind == 'zombies';

// ---- Drawing the controls

// A field that was typed in reports its change when the mouse goes down on something else.
// Redrawing at that moment would replace a button that is being clicked, and the click
// would be lost, so then it waits until the click is over.
let pressedButton = null;
let redrawWaits = false;
addEventListener('pointerdown', event => pressedButton = event.target.closest('button'), true);
for (const type of ['pointerup', 'pointercancel']) {
  addEventListener(type, () => {
    pressedButton = null;
    if (redrawWaits) setTimeout(draw);
    redrawWaits = false;
  }, true);
}

function draw() {
  if (pressedButton) {
    redrawWaits = true;
    return;
  }
  keepFocus(() => {
    drawTabs();
    drawToolbar();
    if (view == 'macro') drawMacroTab();
    else if (view == 'profile') drawProfileTab();
    else if (tab == 'timeline') drawFrames();
    else if (tab != 'still') drawMotion();
    drawMacroMarks();
    updateTabStop();
  });
  updateEffectPreview();
}

// Redrawing replaces buttons, which would drop the keyboard focus. Anything that is
// replaced has a data-key that stays the same, so its successor can be found.
function keepFocus(redraw) {
  const key = document.activeElement?.dataset?.key;
  redraw();
  if (key && document.activeElement?.dataset?.key != key) focusOn(key);
}
function focusOn(key) {
  const same = [...document.querySelectorAll('[data-key]')].find(e => e.dataset.key == key);
  same?.focus({preventScroll: true});
}

function drawTabs() {
  for (const button of $('tabs').children) {
    const name = button.dataset.tab;
    button.setAttribute('aria-selected', name == (view || tab));
    // A profile's theme is finished or dropped before going anywhere else.
    button.hidden = !!editing && name in OTHER_TABS;
  }
  $('p-frames').hidden = !!view || tab != 'timeline';
  $('p-mode').hidden = !!view || isPaintingTab();
  $('p-macro').hidden = view != 'macro';
  $('p-profile').hidden = view != 'profile';
}

function drawToolbar() {
  $('editing').hidden = !editing;
  if (editing) {
    $('editing').querySelector('span').textContent =
      `Editing the theme “${editing.name}”. Your usual theme is kept.`;
  }
  for (const id of ['themes', 'name', 'save', 'delete']) $(id).hidden = !!view || !!editing;
  $('live').setAttribute('aria-pressed', live);

  const painting = isPaintingTab();
  $('board').classList.toggle('paint', painting);
  $('board').classList.toggle('press', view == 'macro');
  document.querySelectorAll('.ink').forEach(e => e.hidden = !painting);
  $('common').hidden = !!view;
  $('brightness').value = theme.brightness;
  showBeside('brightness', theme.brightness + '%');
  $('color').value = hexColor(paintColor);
  setUnlessTyping('hex', hexColor(paintColor));
  $('gpaint').disabled = !$('group').value;

  // Moving a button drops its focus, so only when it has to.
  const place = $({macro: 'mslot', profile: 'pslot'}[view] || 'uslot');
  if ($('undo').parentElement != place) place.append($('undo'), $('redo'));
  drawUndoButtons();
}

function drawUndoButtons() {
  $('undo').disabled = !past.length;
  $('redo').disabled = !future.length;
}

// Leaves a field alone while the user is in it.
function setUnlessTyping(id, value) {
  if (document.activeElement != $(id)) $(id).value = value;
}

// ---- Tabs

for (const [name, title] of Object.entries({...THEME_TABS, ...OTHER_TABS})) {
  const button = element('button', {textContent: title, role: 'tab', onclick: () => openTab(name)});
  button.dataset.tab = name;
  button.dataset.n = '0' + ($('tabs').children.length + 1);
  $('tabs').append(button);
}

function openTab(name) {
  finishRecording();
  if (name in OTHER_TABS) {
    leaveOtherTab();
    view = name;
    if (name == 'profile') post({do: 'programs'});
    draw();
    show();
    return;
  }
  editTheme(() => {
    leaveOtherTab();
    tab = name;
    playing = false;
    if (name == 'timeline') theme.timeline ??= firstTimeline();
  });
}

// Fades the painted keys out and back in.
function firstTimeline() {
  const painted = {color: theme.color, keys: copy(theme.keys), ms: 800, curve: 'ease-in-out'};
  const dark = {color: '000000', keys: {}, ms: 800, curve: 'ease-in-out'};
  return {playback: 'loop', frames: [painted, dark]};
}

// Closes Macros or Profiles and puts the theme's colors back on the picture.
function leaveOtherTab() {
  if (!view) return;
  finishRecording();
  stopShowingSlowly();
  view = '';
  if (lastColors) showColors(lastColors);
}

// ---- The keyboard picture

const keycaps = {};
let tabStop = 'esc';           // the one key that Tab reaches; arrow keys go on from there
let lastColors = null;         // what the preview showed last, in the order of `keys`

function buildKeyboard() {
  for (const key of keys) {
    const cap = element('div', {className: key.press ? 'key' : 'key off'},
      element('i', {textContent: key.label}));
    // Which banks have a macro on it, for the side keys.
    if (SIDE_KEYS.includes(key.name.toUpperCase())) cap.append(element('b'));
    cap.dataset.name = key.name;
    cap.dataset.key = 'key-' + key.name;
    cap.setAttribute('aria-label', key.name.replace('_', ' '));
    const place = {left: key.x, top: key.y, width: key.w, height: key.h};
    for (const side in place) cap.style[side] = `calc(${place[side]} * var(--u))`;
    keycaps[key.name] = cap;
  }
  $('keys').replaceChildren(...keys.map(key => keycaps[key.name]));
  $('count').textContent = keys.length + ' LIGHTS';
}

const setKeyColor = (name, color) => keycaps[name].style.setProperty('--c', color);

// Shows the preview's colors: six hex digits for each key.
function showColors(colors) {
  lastColors = colors;
  if (view == 'macro') return;
  keys.forEach((key, i) => setKeyColor(key.name, '#' + colors.slice(i * 6, i * 6 + 6)));
}

// On the Macros tab the picture shows which keys are held instead.
function showHeldKeys(names) {
  if (view != 'macro') return;
  for (const {name, press} of keys) {
    const held = names.includes(name);
    keycaps[name].classList.toggle('down', held);
    if (press) keycaps[name].setAttribute('aria-pressed', held);
    setKeyColor(name, held ? '#e5ff00' : '#000');
  }
}

// ---- The keyboard picture, used from the keyboard

const canUseKey = key => isPaintingTab() || (view == 'macro' && key.press);

function updateTabStop() {
  const usable = keys.filter(canUseKey);
  if (usable.length && !usable.some(key => key.name == tabStop)) tabStop = usable[0].name;
  for (const key of keys) {
    const cap = keycaps[key.name];
    if (view != 'macro') cap.removeAttribute('aria-pressed');
    if (canUseKey(key)) {
      cap.tabIndex = key.name == tabStop ? 0 : -1;
      cap.setAttribute('role', 'button');
    } else {
      cap.removeAttribute('tabindex');
      cap.removeAttribute('role');
    }
  }
}

// The closest key in a direction. Being in line counts for more than being near.
function neighborOf(name, [right, down]) {
  const middle = key => [key.x + key.w / 2, key.y + key.h / 2];
  const [x, y] = middle(keys.find(key => key.name == name));
  let best = null;
  let bestDistance = Infinity;
  for (const key of keys.filter(canUseKey)) {
    const [keyX, keyY] = middle(key);
    const ahead = (keyX - x) * right + (keyY - y) * down;
    const aside = Math.abs((keyX - x) * down) + Math.abs((keyY - y) * right);
    // Wide keys and the small gaps between rows still count as the same row.
    if (ahead < .4 || (right && aside > .6)) continue;
    const distance = ahead + aside * 2;
    if (distance < bestDistance) [best, bestDistance] = [key.name, distance];
  }
  return best;
}

const ARROWS = {ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1]};

$('keys').addEventListener('keydown', event => {
  const name = event.target.dataset.name;
  if (!name || event.ctrlKey || event.altKey || event.metaKey) return;
  const act = ['Enter', ' '].includes(event.key);
  const erase = ['Delete', 'Backspace'].includes(event.key) && isPaintingTab();
  if (!act && !erase && !ARROWS[event.key]) return;
  event.preventDefault();
  if (ARROWS[event.key]) {
    const next = neighborOf(name, ARROWS[event.key]);
    if (next) keycaps[next].focus();
  } else if (event.repeat) {
    return;
  } else if (view == 'macro') {
    toggleStepKey(name);
  } else {
    editTheme(() => {
      playing = false;
      if (erase) delete paintTarget().keys[name];
      else paintTarget().keys[name] = paintColor;
    });
  }
});
$('keys').addEventListener('focusin', event => {
  if (!event.target.dataset.name) return;
  if (keycaps[tabStop]) keycaps[tabStop].tabIndex = -1;
  tabStop = event.target.dataset.name;
  keycaps[tabStop].tabIndex = 0;
});

// ---- Painting with the mouse

let stroke = null;             // 'paint' or 'erase' while the mouse button is down
let strokePoint = null;        // where the stroke was last seen

// Colors every key between the last point and this one, so a fast drag skips none.
function paintAlongPath({clientX: x, clientY: y}) {
  const target = paintTarget();
  const [fromX, fromY] = strokePoint || [x, y];
  strokePoint = [x, y];
  const steps = Math.ceil(Math.hypot(x - fromX, y - fromY) / 8) || 1;
  for (let i = 1; i <= steps; i++) {
    const name = keyAt(fromX + (x - fromX) * i / steps, fromY + (y - fromY) * i / steps)?.dataset.name;
    if (!name) continue;
    if (stroke == 'erase') delete target.keys[name];
    else target.keys[name] = paintColor;
  }
  if (tab == 'timeline') $('frames').children[frameIndex].firstChild.replaceWith(thumbnail(target));
  show();
}
const keyAt = (x, y) => document.elementFromPoint(x, y)?.closest('.key');

$('board').onpointerdown = event => {
  const name = event.target.closest('.key')?.dataset.name;
  const leftButton = event.button == 0;
  if (view == 'profile') return;
  if (view == 'macro') {
    const canPress = name && !keycaps[name].classList.contains('off');
    if (canPress && leftButton && !recording) toggleStepKey(name);
  } else if (isChasing() && leftButton) {
    if (name) post({do: 'press', name});
  } else if (isPaintingTab() && event.altKey) {
    if (name) {
      paintColor = paintTarget().keys[name] || paintTarget().color;
      draw();
    }
  } else if (isPaintingTab() && event.button != 1) {
    if (playing) {
      playing = false;
      draw();
    }
    stroke = event.button == 2 ? 'erase' : 'paint';
    strokePoint = null;
    $('board').setPointerCapture(event.pointerId);
    paintAlongPath(event);
  }
};
$('board').onpointermove = event => {
  if (stroke) paintAlongPath(event);
};
$('board').onpointerup = $('board').onpointercancel = () => {
  if (!stroke) return;
  stroke = null;
  settle();
};
// The right button erases, so its menu would be in the way. Text fields keep theirs.
oncontextmenu = event => {
  if (event.target.type != 'text') event.preventDefault();
};

// ---- Paint colors

function pickColor(color) {
  paintColor = color.toLowerCase();
  draw();
}

for (const color of SWATCHES) {
  const button = element('button', {className: 'sw', title: '#' + color, onclick: () => pickColor(color)});
  button.style.background = '#' + color;
  button.dataset.color = color;
  $('swatches').append(button);
}
$('color').oninput = event => pickColor(event.target.value.slice(1));
$('hex').oninput = event => {
  const typed = event.target.value.replace('#', '');
  if (/^[0-9a-f]{6}$/i.test(typed)) pickColor(typed);
};
$('hex').onblur = () => $('hex').value = hexColor(paintColor);

$('group').append(new Option('Paint a group…', ''), ...Object.keys(GROUPS).map(name => new Option(name)));
$('group').onchange = draw;
$('gpaint').onclick = () => editTheme(() => {
  for (const name of GROUPS[$('group').value].split(' ')) paintTarget().keys[name] = paintColor;
});
$('fill').onclick = () => editTheme(() => {
  paintTarget().color = paintColor;
  paintTarget().keys = {};
});
$('clear').onclick = () => editTheme(() => paintTarget().keys = {});

$('brightness').oninput = event => {
  theme.brightness = +event.target.value;
  draw();
  show();
};
$('brightness').onchange = settle;

// ---- Dragging a swatch onto a key. A press without moving is still a click.

let carried = null;            // the swatch's color, and where the press began
let dropKey = null;

function aimAt(cap) {
  dropKey?.classList.remove('drop');
  dropKey = cap;
  dropKey?.classList.add('drop');
}
function dropNothing() {
  carried = null;
  aimAt(null);
  $('chip').hidden = true;
}

$('swatches').onpointerdown = event => {
  const color = event.target.dataset.color;
  if (color && event.button == 0) carried = {color, x: event.clientX, y: event.clientY};
};
addEventListener('pointermove', event => {
  if (!carried) return;
  if (!(event.buttons & 1)) return dropNothing();
  const {clientX: x, clientY: y} = event;
  if ($('chip').hidden && Math.hypot(x - carried.x, y - carried.y) < 5) return;
  Object.assign($('chip').style, {left: x + 'px', top: y + 'px', background: '#' + carried.color});
  $('chip').hidden = false;
  aimAt(keyAt(x, y));
});
addEventListener('pointerup', () => {
  if (carried && dropKey) {
    const {color} = carried;
    const {name} = dropKey.dataset;
    editTheme(() => {
      playing = false;
      paintTarget().keys[name] = color;
    });
  }
  dropNothing();
});
addEventListener('pointercancel', dropNothing);
addEventListener('blur', dropNothing);

// ---- Frames

// A small picture of one frame.
function thumbnail(frame) {
  const canvas = element('canvas', {width: 120, height: 38});
  const context = canvas.getContext('2d');
  for (const key of keys) {
    context.fillStyle = hexColor(frame.keys[key.name] || frame.color);
    context.fillRect(key.x * 5, key.y * 5, key.w * 5 - 1, key.h * 5 - 1);
  }
  return canvas;
}

function drawFrames() {
  const {frames, playback} = theme.timeline;
  frameIndex = Math.min(frameIndex, frames.length - 1);
  const frame = frames[frameIndex];

  $('frames').replaceChildren(...frames.map(frameButton));
  if (!playing) $('frames').children[frameIndex].scrollIntoView({block: 'nearest', inline: 'nearest'});
  $('play').textContent = playing ? 'Stop' : 'Play';
  $('playback').value = playback;
  $('add').disabled = $('dup').disabled = frames.length >= 200;
  $('del').disabled = frames.length < 2;
  $('left').disabled = frameIndex == 0;
  $('right').disabled = frameIndex == frames.length - 1;
  setUnlessTyping('ms', frame.ms);

  $('presets').replaceChildren(...Object.entries(CURVE_BUTTONS).map(([name, curve]) => {
    const button = element('button', {
      textContent: name,
      onclick: () => editTheme(() => paintTarget().curve = copy(curve)),
    });
    button.dataset.key = 'curve-' + name;
    button.setAttribute('aria-pressed', JSON.stringify(curve) == JSON.stringify(frame.curve));
    return button;
  }));
  drawCurve(frame.curve);
}

function frameButton(frame, index) {
  const caption = element('span', {}, element('b', {textContent: index + 1}), timeText(frame.ms));
  const button = element('button', {className: 'frame', onclick: () => {
    frameIndex = index;
    playing = false;
    draw();
    show();
  }}, thumbnail(frame), caption);
  button.dataset.key = 'frame-' + index;
  button.setAttribute('aria-pressed', index == frameIndex && !playing);
  return button;
}

// Marks the frame that is playing, `ms` after the start.
function markPlayingFrame(ms) {
  if (view || tab != 'timeline' || !playing) return;
  const {frames, playback} = theme.timeline;
  // Every blend, as the frame it starts from and how long it takes.
  const blends = frames.map((frame, i) => [i, frame.ms]);
  if (playback != 'loop') blends.pop();
  if (playback == 'ping-pong') {
    for (let i = frames.length - 1; i > 0; i--) blends.push([i, frames[i - 1].ms]);
  }
  const total = blends.reduce((sum, [, time]) => sum + time, 0);
  let current = frames.length - 1;
  if (total && !(playback == 'once' && ms >= total)) {
    let left = ms % total;
    for (const [index, time] of blends) {
      if (left < time) {
        current = index;
        break;
      }
      left -= time;
    }
  }
  [...$('frames').children].forEach((button, i) => button.classList.toggle('on', i == current));
}

$('play').onclick = () => {
  playing = !playing;
  restartPreview = playing;
  draw();
  show();
};
const editFrames = change => editTheme(() => {
  change(theme.timeline.frames);
  playing = false;
});
const insertFrame = frame => editFrames(frames => frames.splice(++frameIndex, 0, frame));
const moveFrame = by => editFrames(frames => {
  const [moved] = frames.splice(frameIndex, 1);
  frameIndex += by;
  frames.splice(frameIndex, 0, moved);
});
$('add').onclick = () => {
  const {ms, curve} = paintTarget();
  insertFrame({color: '000000', keys: {}, ms, curve: copy(curve)});
};
$('dup').onclick = () => insertFrame(copy(paintTarget()));
$('del').onclick = () => editFrames(frames => {
  frames.splice(frameIndex, 1);
  frameIndex = Math.max(0, frameIndex - 1);
});
$('left').onclick = () => moveFrame(-1);
$('right').onclick = () => moveFrame(1);
$('playback').onchange = event => editTheme(() => theme.timeline.playback = event.target.value);
$('ms').onchange = event => {
  const ms = Math.min(60000, Math.max(20, Math.round(+event.target.value) || 500));
  event.target.value = ms;
  editTheme(() => paintTarget().ms = ms);
};

// ---- The blend curve of a frame

// From curve values to the drawing and back. There is room to overshoot above and below.
const curveX = x => 15 + x * 140;
const curveY = y => 120 - y * 70;
const fromCurveX = x => (x - 15) / 140;
const fromCurveY = y => (120 - y) / 70;

function drawCurve(curve) {
  if (curve == 'hold') {
    $('curve').innerHTML = '<path d="M15 120H155V50" fill="none" stroke="#e5ff00" stroke-width="2.5"/>';
    return;
  }
  const [x1, y1, x2, y2] = CURVES[curve] || curve;
  const first = `${curveX(x1)} ${curveY(y1)}`;
  const second = `${curveX(x2)} ${curveY(y2)}`;
  const handle = (index, name, x, y) =>
    `<circle data-i="${index}" data-key="handle-${index}" cx="${curveX(x)}" cy="${curveY(y)}" r="8"
      fill="#e5ff00" tabindex="0" role="slider" aria-label="${name} handle"
      aria-valuemin="0" aria-valuemax="1" aria-valuenow="${x}" aria-valuetext="${x}, ${y}">
      <title>Arrow keys move it too, Shift+arrow further</title></circle>`;
  $('curve').innerHTML = `
    <path d="M15 120H155M15 50H155" stroke="#4b4e53"/>
    <path d="M15 120L${first}M155 50L${second}" stroke="#a0a5ad"/>
    <path d="M15 120C${first} ${second} 155 50" fill="none" stroke="#e5ff00" stroke-width="2.5"/>
    ${handle(0, 'First', x1, y1)}
    ${handle(2, 'Second', x2, y2)}`;
}

// Puts a handle somewhere. `index` is where its x is in the curve's four numbers.
function moveHandle(index, x, y) {
  const between = (value, low, high) => Math.round(Math.min(high, Math.max(low, value)) * 100) / 100;
  const frame = paintTarget();
  const curve = [...(CURVES[frame.curve] || frame.curve)];
  curve[index] = between(x, 0, 1);
  curve[index + 1] = between(y, -.6, 1.6);
  frame.curve = curve;
  keepFocus(() => drawCurve(curve));
  show();
}

let heldHandle = null;
$('curve').onpointerdown = event => {
  const index = event.target.dataset.i;
  if (!index) return;
  heldHandle = +index;
  $('curve').setPointerCapture(event.pointerId);
};
$('curve').onpointermove = event => {
  if (heldHandle === null) return;
  const box = $('curve').getBoundingClientRect();
  moveHandle(heldHandle, fromCurveX(event.clientX - box.left), fromCurveY(event.clientY - box.top));
};
$('curve').onpointerup = $('curve').onpointercancel = () => {
  if (heldHandle === null) return;
  heldHandle = null;
  draw();
  settle();
};

let nudged = false;
$('curve').addEventListener('keydown', event => {
  const index = event.target.dataset.i;
  const arrow = ARROWS[event.key];
  if (!index || !arrow || event.ctrlKey || event.altKey) return;
  event.preventDefault();
  if (playing) {
    playing = false;
    draw();
  }
  const step = event.shiftKey ? .1 : .01;
  const {curve} = paintTarget();
  const numbers = CURVES[curve] || curve;
  nudged = true;
  moveHandle(+index, numbers[+index] + arrow[0] * step, numbers[+index + 1] - arrow[1] * step);
});
// Holding an arrow key is one undo step, which ends when the key comes up.
function finishNudge() {
  if (!nudged) return;
  nudged = false;
  draw();
  settle();
}
$('curve').addEventListener('keyup', finishNudge);
addEventListener('blur', finishNudge);

// ---- Modes and Effects

// Which setting a color field changes: effects have one color, modes have up to three.
const colorSetting = id => tab == 'animation' ? 'color' : id.replace('c', 'color');

function drawMotion() {
  const settings = motionSettings();
  const choices = motionChoices();
  const chosen = choices[settings.kind];

  $('kinds').replaceChildren(...Object.entries(choices).map(([kind, choice]) => {
    const button = element('button', {
      textContent: choice.name,
      onclick: () => editTheme(() => theme[tab] = {kind, ...copy(choice.set)}),
    });
    button.dataset.key = 'kind-' + kind;
    button.setAttribute('aria-pressed', kind == settings.kind);
    return button;
  }));
  $('about').textContent = chosen.about;

  const ownColors = !settings.random;
  const hasTrail = !chosen.trail || settings.trail > 0;
  drawMotionColor('l1', 'c1', ownColors && chosen.a);
  drawMotionColor('l2', 'c2', ownColors && hasTrail && chosen.b);
  drawMotionColor('l3', 'c3', chosen.c);

  $('lc').hidden = !chosen.palette && !chosen.random;
  $('random').checked = chosen.palette ? !settings.colors.length : !!settings.random;
  drawPalette(chosen.palette ? settings.colors : []);
  $('lt').hidden = !chosen.trail;
  $('trail').value = settings.trail ?? 0;
  showBeside('trail', settings.trail ? `${settings.trail} key${settings.trail == 1 ? '' : 's'}` : 'none');

  $('ld').hidden = !chosen.dirs;
  if (chosen.dirs) {
    $('dir').replaceChildren(...Object.entries(chosen.dirs).map(([value, text]) => new Option(text, value)));
    $('dir').value = settings.direction;
  }
  $('lw').hidden = !chosen.whole;
  $('whole').checked = !!settings.whole;
  $('lz').hidden = !chosen.chase;
  const zombieSpeed = settings.zombie_speed ?? 25;
  $('zspeed').value = zombieSpeed;
  showBeside('zspeed', `${zombieSpeed}% of the survivor's`);
  drawSpeed(settings, chosen);
}

function drawMotionColor(labelId, inputId, name) {
  $(labelId).hidden = !name;
  if (!name) return;
  $(labelId).querySelector('span').textContent = name;
  $(inputId).value = hexColor(motionSettings()[colorSetting(inputId)]);
}

// The colors of the fireworks, each with a button to remove it. None means random.
function drawPalette(colors) {
  $('addcolor').hidden = !colors.length;
  $('addcolor').disabled = colors.length >= MOST_COLORS;
  $('palette').replaceChildren(...colors.map((color, i) => {
    const field = element('input', {type: 'color', value: hexColor(color)});
    field.setAttribute('aria-label', `Color ${i + 1}`);
    field.dataset.key = 'palette-' + i;
    field.oninput = () => {
      colors[i] = field.value.slice(1);
      show();
    };
    field.onchange = settle;
    const remove = element('button', {
      textContent: '×',
      title: 'Remove this color',
      disabled: colors.length == 1,
      onclick: () => editTheme(() => colors.splice(i, 1)),
    });
    remove.setAttribute('aria-label', `Remove color ${i + 1}`);
    remove.dataset.key = 'palette-remove-' + i;
    return element('span', {}, field, remove);
  }));
}

let lastPalette = FIRST_PALETTE;      // comes back when random is switched off again
$('random').onchange = event => editTheme(() => {
  const settings = motionSettings();
  if (!settings.colors) {
    settings.random = event.target.checked;
    return;
  }
  if (event.target.checked) lastPalette = settings.colors;
  settings.colors = event.target.checked ? [] : copy(lastPalette);
});
$('addcolor').onclick = () => editTheme(() => {
  const {colors} = motionSettings();
  const unused = SWATCHES.find(color => color != '000000' && !colors.includes(color));
  colors.push(unused || MISSING_COLOR);
});

// The slider goes from slow to fast in equal ratios, so both ends are easy to set.
const sliderPeriod = ({fast, slow}) => Math.round(slow * (fast / slow) ** ($('speed').value / 100));

function drawSpeed(settings, chosen) {
  const period = settings.period_ms;
  // While it is dragged, leave the slider where the hand is.
  if (document.activeElement != $('speed') || sliderPeriod(chosen) != period) {
    $('speed').value = 100 * Math.log(period / chosen.slow) / Math.log(chosen.fast / chosen.slow);
  }
  showBeside('speed', timeText(period));
}

for (const id of ['c1', 'c2', 'c3']) {
  $(id).oninput = event => {
    motionSettings()[colorSetting(id)] = event.target.value.slice(1);
    show();
  };
  $(id).onchange = settle;
}
$('dir').onchange = event => editTheme(() => motionSettings().direction = event.target.value);
$('whole').onchange = event => editTheme(() => motionSettings().whole = event.target.checked);
$('trail').oninput = event => {
  motionSettings().trail = +event.target.value;
  draw();
  show();
};
$('trail').onchange = settle;
$('zspeed').oninput = event => {
  motionSettings().zombie_speed = +event.target.value;
  draw();
  show();
};
$('zspeed').onchange = settle;
$('speed').oninput = () => {
  motionSettings().period_ms = sliderPeriod(motionChoices()[motionSettings().kind]);
  draw();
  show();
};
$('speed').onchange = settle;

// In the zombie chase any key drops a bullet, as it does on the real keyboard.
addEventListener('keydown', event => {
  const name = isChasing() && !event.repeat && keyNameOf(event.code);
  if (name) post({do: 'press', name});
});

// ---- The keyboard's own effects. They run inside the keyboard, so the picture is only
// roughly what they look like.

let effectShown = false;       // the preview is showing one of them
let effectFrame = 0;

// Draws the effect only while someone can see it.
function updateEffectPreview() {
  const needed = effectShown && view != 'macro';
  if (needed && !effectFrame) effectFrame = requestAnimationFrame(drawEffect);
  if (!needed && effectFrame) {
    cancelAnimationFrame(effectFrame);
    effectFrame = 0;
  }
}

function drawEffect(now) {
  effectFrame = requestAnimationFrame(drawEffect);
  const shown = view == 'profile' && previewed || theme;
  const brightness = shown.brightness / 100;
  for (const key of keys) {
    const [color, level] = effectColor(shown.animation, key, now / shown.animation.period_ms);
    setKeyColor(key.name, `color-mix(in srgb, ${color} ${level * brightness * 100}%, #000)`);
  }
}

// A key's color and strength after `turns` rounds of the effect.
function effectColor({kind, color, direction}, key, turns) {
  const rainbow = part => `hsl(${part * 360 % 360} 100% 50%)`;
  if (kind == 'breathing') return [hexColor(color), .5 - .5 * Math.cos(turns * 2 * Math.PI)];
  if (kind == 'ripple') return [hexColor(color), .12];
  if (kind == 'cycle' || key.name == 'logo') return [rainbow(turns), 1];
  const x = (key.x + key.w / 2) / 24;
  const y = (key.y + key.h / 2) / 7.5;
  const fromMiddle = Math.hypot(x - .5, (y - .5) * .3) * 2;
  const along = {
    horizontal: x,
    'horizontal-reverse': -x,
    vertical: y,
    'vertical-reverse': -y,
    out: fromMiddle,
    in: -fromMiddle,
  }[direction];
  return [rainbow(turns - along), 1];
}
