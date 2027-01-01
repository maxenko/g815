// The Macros tab: key sequences built step by step, from ready-made motions or by recording,
// and the side keys they are on.

const currentMacro = () => macros.list[macroIndex];
const keysOfStep = step => step.keys ? step.keys.split('+') : [];
const isUsable = macro => macro.steps.length > 0;      // g815d refuses a macro without steps
const clampStepMs = value => Math.min(60000, Math.max(5, Math.round(+value) || 33));

// ---- Reading and saving macros.toml

function readMacros(data) {
  const list = Object.entries(data.macros || {}).map(([name, {repeat, jitter, steps}]) => ({
    name,
    repeat: repeat || 'once',
    jitter: jitter || 0,
    steps: steps.map(step => ({keys: step.keys || '', ms: step.ms || 33})),
  }));
  return {list, keys: data.keys || {}};
}

// Names are the user's own, so they go in an object without built-in names like __proto__.
function macroFile() {
  const file = {macros: Object.create(null), keys: {}};
  for (const {name, repeat, jitter, steps} of macros.list.filter(isUsable)) {
    file.macros[name] = {repeat, jitter, steps};
  }
  for (const bank of ['all', ...BANKS]) {
    for (const [key, name] of Object.entries(macros.keys[bank] || {})) {
      if (file.macros[name]) (file.keys[bank] ??= {})[key] = name;
    }
  }
  return file;
}

let savedMacros = '';          // as last loaded or saved, to skip saves that change nothing

function saveMacros() {
  const data = macroFile();
  const text = JSON.stringify(data);
  if (text == savedMacros) return;
  savedMacros = text;
  post({do: 'macros', data});
}

// ---- What a side key does

// An action from a settings file in a few words. Macros and shortcuts go by name.
function describeAction(action) {
  if (typeof action == 'string') return action;
  if (action?.text != null) return `types “${action.text}”`;
  if (action?.theme) return `${action.theme} theme`;
  if (action?.open) return `opens ${action.open}`;
  if (action?.run) return `runs ${action.run[0]}`;
  return 'several steps';
}

// The same for a small cell, where anything but a name is only its kind: text, open or run.
function shortDescription(action) {
  if (typeof action == 'string') return action;
  if (action?.theme) return describeAction(action);
  const first = Array.isArray(action) ? action[0] : action;
  return typeof first == 'object' ? Object.keys(first)[0] || 'steps' : 'steps';
}

// What a side key does when nothing here says otherwise, looked up in g815d's order.
// A macro's name, an action from g815.toml, or nothing.
function usualAction(bank, key) {
  return macros.keys[bank]?.[key] ?? settingsKeys[bank]?.[key] ??
    macros.keys.all?.[key] ?? settingsKeys.all?.[key];
}

// Every table of side keys that may name a macro, in macros and in profiles.
function sideKeyTables() {
  const owners = [macros, ...profiles, ...profiles.flatMap(profile => profile.versions)];
  return owners.flatMap(owner => Object.values(owner.keys));
}
function forEachUseOf(macroName, change) {
  for (const table of sideKeyTables()) {
    for (const key in table) {
      if (table[key] == macroName) change(table, key);
    }
  }
}

// Whether an action is a macro: one by name, or steps written out in g815.toml.
function isMacro(action) {
  return !!action?.steps || macros.list.some(({name}) => name == action);
}

// Marks the side keys that have a macro on the picture, with the banks it is in. MR has
// no light and so no place there. An open profile shows what it changes.
function drawMacroMarks() {
  const action = view == 'profile' && currentProfile() ? actionInProfile : usualAction;
  for (const key of SIDE_KEYS) {
    const mark = keycaps[key.toLowerCase()]?.querySelector('b');
    if (!mark) continue;
    const banks = BANKS.filter(bank => isMacro(action(bank, key)));
    mark.textContent = banks.join(' ');
    mark.title = banks.map(bank => `${bank}: ${describeAction(action(bank, key))}`).join('\n');
  }
}

// Fills a grid with one row for each bank and one cell for each side key.
function drawSideKeys(grid, makeCell) {
  const heading = text => element('span', {textContent: text});
  const rows = BANKS.map(bank => [heading(bank), ...SIDE_KEYS.map(key => makeCell(bank, key))]);
  grid.replaceChildren(element('span'), ...SIDE_KEYS.map(heading), ...rows.flat());
}

// ---- Drawing the tab

function drawMacroTab() {
  const macro = currentMacro();
  const lastStep = Math.max(0, (macro?.steps.length || 0) - 1);
  stepIndex = Math.max(0, Math.min(stepIndex, lastStep));
  const step = macro?.steps[stepIndex];

  const names = macros.list.map(({name}, i) => new Option(name, i));
  $('macros').replaceChildren(...(names.length ? names : [new Option('No macros yet', '')]));
  $('macros').value = macro ? macroIndex : '';
  document.querySelectorAll('.has').forEach(e => e.hidden = !macro);
  drawSideKeys($('grid'), (bank, key) => macroSideKey(macro, bank, key));
  showHeldKeys(recording ? recording.down : step ? keysOfStep(step) : []);
  if (!macro) return;

  setUnlessTyping('mname', macro.name);
  $('repeat').value = macro.repeat;
  $('jitter').value = macro.jitter;
  showBeside('jitter', macro.jitter ? `±${macro.jitter}%` : 'exact');
  $('record').setAttribute('aria-pressed', !!recording);
  $('record').textContent = recording ? 'Stop recording' : 'Record keys';
  $('slow').textContent = slowTimer ? 'Stop' : 'Show slowly';
  drawSteps(macro.steps, step);
}

function drawSteps(steps, chosen) {
  $('steps').replaceChildren(...steps.map(stepButton));
  $('steps').children[stepIndex]?.scrollIntoView({block: 'nearest', inline: 'nearest'});
  setUnlessTyping('sms', chosen ? chosen.ms : '');
  for (const id of ['sdup', 'sdel', 'sall', 'mirror', 'slow', 'sms']) $(id).disabled = !chosen;
  $('sleft').disabled = stepIndex == 0;
  $('sright').disabled = !chosen || stepIndex == steps.length - 1;
  const total = steps.reduce((sum, step) => sum + step.ms, 0);
  $('total').textContent = chosen ? `${steps.length} step${steps.length == 1 ? '' : 's'}, ${timeText(total)} in all` : '';
}

function stepButton(step, index) {
  const label = name => SHORT_LABELS[name] || keys.find(key => key.name == name)?.label || name;
  const caption = keysOfStep(step).map(label).join(' ') || 'pause';
  const button = element('button', {className: 'step', onclick: () => {
    finishRecording();
    stopShowingSlowly();
    stepIndex = index;
    draw();
  }}, caption, element('small', {textContent: step.ms + ' ms'}));
  button.dataset.key = 'step-' + index;
  button.setAttribute('aria-pressed', index == stepIndex);
  return button;
}

// A side key's button: puts the open macro on it, or takes it off.
function macroSideKey(macro, bank, key) {
  const own = macros.keys[bank]?.[key];
  const isThis = !!macro && own == macro.name;
  const action = usualAction(bank, key);
  const hasMacro = isMacro(action);
  const text = action ? (hasMacro ? '▶ ' : '') + shortDescription(action) : '–';
  const button = element('button', {
    textContent: text,
    title: text,
    disabled: !macro,
    className: isThis ? 'mine' : hasMacro ? 'macro' : 'plain',
    onclick: () => {
      finishRecording();
      if (!isUsable(macro)) return showError('Add a step to this macro first');
      editMacrosOrProfiles(() => {
        const table = macros.keys[bank] ??= {};
        if (isThis) delete table[key];
        else table[key] = macro.name;
      });
    },
  });
  button.dataset.key = `macro-${bank}-${key}`;
  button.setAttribute('aria-label', `${bank} ${key}: ${text}`);
  button.setAttribute('aria-pressed', isThis);
  return button;
}

// ---- Macros

$('macros').onchange = event => {
  const index = +event.target.value;
  finishRecording();
  stopShowingSlowly();
  macroIndex = index;
  stepIndex = 0;
  draw();
};
$('mnew').onclick = () => editMacrosOrProfiles(() => {
  const name = freeName('Macro 1', macros.list.map(macro => macro.name));
  macros.list.push({name, repeat: 'once', jitter: 0, steps: []});
  macroIndex = macros.list.length - 1;
  stepIndex = 0;
});
$('mname').onchange = event => {
  const macro = currentMacro();
  const name = event.target.value.trim();
  event.target.blur();
  const isSame = other => other != macro && other.name.toLowerCase() == name.toLowerCase();
  if (!name || macros.list.some(isSame)) {
    showError(name ? 'Another macro has that name' : 'A macro needs a name');
    return draw();
  }
  editMacrosOrProfiles(() => {
    forEachUseOf(macro.name, (table, key) => table[key] = name);
    macro.name = name;
  });
};
$('mdel').onclick = () => editMacrosOrProfiles(() => {
  const [deleted] = macros.list.splice(macroIndex, 1);
  forEachUseOf(deleted.name, (table, key) => delete table[key]);
  macroIndex = Math.max(0, macroIndex - 1);
  stepIndex = 0;
});
$('repeat').onchange = event => editMacrosOrProfiles(() => currentMacro().repeat = event.target.value);
$('jitter').oninput = event => {
  currentMacro().jitter = +event.target.value;
  drawMacroTab();
};
$('jitter').onchange = () => editMacrosOrProfiles(() => {});

// ---- Steps

const editSteps = change => editMacrosOrProfiles(() => change(currentMacro().steps));

// Puts a step after the chosen one.
const insertStep = makeStep => editSteps(steps => {
  const chosen = steps[stepIndex];
  stepIndex = steps.length ? stepIndex + 1 : 0;
  steps.splice(stepIndex, 0, makeStep(chosen));
});
const moveStep = by => editSteps(steps => {
  const [moved] = steps.splice(stepIndex, 1);
  stepIndex += by;
  steps.splice(stepIndex, 0, moved);
});
$('sadd').onclick = () => insertStep(chosen => ({keys: '', ms: chosen?.ms || 33}));
$('sdup').onclick = () => insertStep(copy);
$('sdel').onclick = () => editSteps(steps => {
  steps.splice(stepIndex, 1);
  stepIndex = Math.max(0, stepIndex - 1);
});
$('sleft').onclick = () => moveStep(-1);
$('sright').onclick = () => moveStep(1);
$('sms').onchange = event => {
  const ms = clampStepMs(event.target.value);
  event.target.value = ms;
  editSteps(steps => steps[stepIndex].ms = ms);
};
$('sall').onclick = () => {
  const ms = clampStepMs($('sms').value);
  editSteps(steps => steps.forEach(step => step.ms = ms));
};
$('mirror').onclick = () => editSteps(steps => {
  const other = {left: 'right', right: 'left', a: 'd', d: 'a'};
  for (const step of steps) step.keys = keysOfStep(step).map(key => other[key] || key).join('+');
});

// A key clicked on the picture is added to the chosen step, or taken out again.
function toggleStepKey(name) {
  if (!currentMacro()) $('mnew').click();
  editSteps(steps => {
    if (!steps.length) steps.push({keys: '', ms: 33});
    const step = steps[stepIndex];
    const held = keysOfStep(step);
    const now = held.includes(name) ? held.filter(key => key != name) : [...held, name];
    step.keys = now.join('+');
  });
}

// ---- Motions

$('motion').append(...Object.keys(MOTIONS).map(name => new Option(name)));
$('madd').onclick = () => editSteps(steps => {
  const [left, down, right, up] = $('dirs').value.split(' ');
  // The keys for each digit of a number pad.
  const keysFor = {
    1: [left, down], 2: [down], 3: [right, down],
    4: [left], 5: [], 6: [right],
    7: [left, up], 8: [up], 9: [right, up],
  };
  const digits = [...MOTIONS[$('motion').value]];
  const last = $('hit').value;
  for (const digit of digits) steps.push({keys: keysFor[digit].join('+'), ms: MOTION_STEP_MS});
  if (last) steps.push({keys: [...keysFor[digits.at(-1)], last].join('+'), ms: 50});
  stepIndex = steps.length - 1;
});

// ---- Showing the steps one by one, slowly enough to follow

let slowTimer = 0;

function stopShowingSlowly() {
  clearTimeout(slowTimer);
  slowTimer = 0;
}
function showNextSlowly() {
  slowTimer = setTimeout(() => {
    if (stepIndex < currentMacro().steps.length - 1) {
      stepIndex++;
      showNextSlowly();
    } else {
      slowTimer = 0;
      draw();
    }
  }, 300);
  draw();
}
$('slow').onclick = () => {
  finishRecording();
  if (slowTimer) {
    stopShowingSlowly();
    draw();
  } else {
    stepIndex = 0;
    showNextSlowly();
  }
};

// ---- Recording

// While recording: the macro it is for, its steps so far, the keys that are down now,
// and when the last of them changed.
let recording = null;

function startRecording() {
  stopShowingSlowly();
  recording = {macro: currentMacro(), steps: [], down: [], since: 0};
  $('record').blur();
  draw();
}

// Every key goes to the recording and nowhere else, so Tab or F5 can be recorded too.
function recordKey(event) {
  event.preventDefault();
  event.stopImmediatePropagation();
  const name = keyNameOf(event.code);
  const pressed = event.type == 'keydown';
  const wasDown = recording.down.includes(name);
  if (!name || event.repeat || pressed == wasDown) return;
  if (pressed && name == 'enter' && event.ctrlKey) {
    finishRecording({dropTrailingModifiers: true});
    $('record').focus();
    return;
  }
  endLastStep(event.timeStamp);
  recording.down = pressed ? [...recording.down, name] : recording.down.filter(key => key != name);
  recording.steps.push({keys: recording.down.join('+'), ms: 0});
  showHeldKeys(recording.down);
}
function endLastStep(now) {
  if (recording.steps.length) recording.steps.at(-1).ms = now - recording.since;
  recording.since = now;
}

// Ends the recording and returns its steps, tidied up.
function takeRecording({dropTrailingModifiers = false} = {}) {
  endLastStep(performance.now());
  const {steps, down} = recording;
  recording = null;
  if (dropTrailingModifiers) {
    // Ctrl before Ctrl+Enter, or Alt before Alt+Tab, is about leaving, not part of the macro.
    const leaving = down.filter(key => /^[lr](ctrl|shift|alt|win)$/.test(key));
    const without = step => keysOfStep(step).filter(key => !leaving.includes(key)).join('+');
    while (steps.length && without(steps.at(-1)) != steps.at(-1).keys) {
      const rest = without(steps.at(-1));
      if (rest && rest != steps.at(-2)?.keys) break;
      steps.pop();
    }
  }
  // The wait before Stop was clicked.
  while (steps.length && !steps.at(-1).keys) steps.pop();
  return steps
    .filter((step, i) => step.ms >= 5 || i == steps.length - 1)
    .slice(0, 500)
    .map(({keys, ms}) => ({keys, ms: clampStepMs(ms)}));
}

// Puts the recorded steps in the macro they were recorded for. Anything that could change
// which macro that is calls this first. Does nothing if no recording is running.
function finishRecording(options) {
  if (!recording) return;
  const {macro} = recording;
  const steps = takeRecording(options);
  editMacrosOrProfiles(() => {
    if (!steps.length) return;
    macro.steps = steps;
    stepIndex = 0;
  });
}

$('record').onclick = () => recording ? finishRecording() : startRecording();
for (const type of ['keydown', 'keyup']) {
  addEventListener(type, event => {
    if (recording) recordKey(event);
  }, true);
}
// Another window gets the keys now, and their release would never arrive here.
addEventListener('blur', () => finishRecording({dropTrailingModifiers: true}));
