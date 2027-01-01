// Messages from the program behind this page, saved themes, and shortcuts for the whole
// window. Goes last, because it starts everything.

// ---- Saved themes

$('themes').onchange = event => {
  if (event.target.value) post({do: 'load', name: event.target.value});
};
$('save').onclick = () => {
  const name = $('name').value.trim();
  if (!name) {
    showError('Type a name for the theme first');
    $('name').focus();
    return;
  }
  const existing = savedThemeNames().find(known => known.toLowerCase() == name.toLowerCase());
  // Saving the theme that is open needs no question.
  const isOther = existing && existing != $('themes').value;
  if (isOther && !confirm(`Replace the saved theme "${existing}"?`)) return;
  saveTheme({name: existing || name, look: themeFile()});
};
$('delete').onclick = () => {
  const name = $('themes').value;
  if (!name) return;
  const usesIt = profile => [profile, ...profile.versions].some(part => part.theme == name);
  const users = profiles.filter(usesIt).map(profile => profile.name).join(', ');
  const warning = users ? ` It is used by: ${users}.` : '';
  if (confirm(`Delete the saved theme "${name}"? This can't be undone.${warning}`)) {
    post({do: 'delete', name});
  }
};

// Shows which saved theme is open, if any, so Save never goes to another one.
function showThemeName(name) {
  $('themes').value = name || '';
  $('name').value = name || '';
  $('delete').disabled = !name;
}

// ---- Controls for the whole window

$('undo').onclick = undo;
$('redo').onclick = redo;
$('live').onclick = () => {
  live = !live;
  draw();
  show();
};
$('run').onclick = () => post({do: 'run'});
$('skin').onchange = event => {
  wearSkin(event.target.value);
  post({do: 'skin', name: event.target.value});
};
function wearSkin(skin) {
  document.documentElement.dataset.skin = skin;
  $('skin').value = skin;
}

addEventListener('keydown', event => {
  if (event.key == 'Escape') return dropNothing();
  if (!event.ctrlKey || event.altKey) return;
  const key = event.key.toLowerCase();
  if (key == 's') {
    event.preventDefault();   // the browser would save the page
    // Macros and profiles save themselves.
    if (!view && !event.repeat) $(editing ? 'done' : 'save').click();
    return;
  }
  // Text fields have an undo of their own, and the shortcut window covers the rest.
  if (event.target.type == 'text' || document.querySelector('dialog[open]')) return;
  if (key == 'z' && !event.shiftKey) undo();
  else if (key == 'y' || key == 'z') redo();
  else return;
  event.preventDefault();
});
// Holding Enter on a button must not press it again and again. Enter also ends a recording,
// and would otherwise start the next one.
addEventListener('keydown', event => {
  if (event.repeat && event.key == 'Enter' && event.target.tagName == 'BUTTON') event.preventDefault();
}, true);

// ---- Messages from the program, one function for each type

const MESSAGES = {
  // The first message: the keyboard's layout and what it shows now.
  start(message) {
    keys = message.keys;
    wearSkin(message.skin);
    buildKeyboard();
    const label = key => key.label + (key.name.startsWith('num') ? ' (pad)' : '');
    const pressable = keys.filter(key => key.press);
    $('hit').append(new Option('nothing', ''), ...pressable.map(key => new Option(label(key), key.name)));
    $('hit').value = 'u';
    openTheme(message.look);
    showThemeName(message.name);
    themeOnDisk = comparable(message.look);
    makeBaseline('theme');
    draw();
    show({write: false});
  },

  // One picture of the preview: a color for each key, `ms` after the start.
  frame({colors, ms}) {
    effectShown = false;
    updateEffectPreview();
    showColors(colors);
    markPlayingFrame(ms);
  },

  // The preview is an effect of the keyboard itself, which this page draws on its own.
  builtin() {
    lastColors = null;
    effectShown = true;
    updateEffectPreview();
  },

  // Sent every second.
  status({running, rate}) {
    let text = '';
    if (!running) text = 'The keyboard program is not running';
    else if (view) text = '';
    else if (tab == 'animation') text = 'Runs inside the keyboard. Preview is approximate.';
    else if (tab == 'mode' || playing) {
      text = `${rate} update${rate == 1 ? '' : 's'} a second, the keyboard's real pace`;
    }
    $('rate').textContent = text;
    $('run').hidden = running;
  },

  // ---- Files that were read, at the start or because something else changed them

  // The usual theme.
  theme({look, name}) {
    // A change to g815.toml sends this too, even if the theme is as it was. Reading it again
    // would lose what is not on disk: the other frames while one is edited, for example.
    if (comparable(look) == themeOnDisk) return;
    themeOnDisk = comparable(look);
    if (editing) {
      replaceWaitingTheme(look);
    } else {
      openTheme(look);
      showThemeName(name);
      restartPreview = true;
      writeTheme = false;     // what was waiting to be written is replaced
      makeBaseline('theme');
      draw();
    }
    show({write: false});
  },

  macros({data, keys: fromSettings}) {
    // A running recording goes into the new version of its macro, as an edit made here.
    const recorded = recording && {name: recording.macro.name, steps: takeRecording()};
    const openName = currentMacro()?.name;
    stopShowingSlowly();
    macros = readMacros(data);
    settingsKeys = fromSettings;
    macroIndex = Math.max(0, macros.list.findIndex(macro => macro.name == openName));
    savedMacros = JSON.stringify(macroFile());
    savedProfiles = JSON.stringify(profileFile());
    makeBaseline('macros');
    draw();
    if (recorded?.steps.length) {
      const macro = macros.list.find(({name}) => name == recorded.name);
      if (macro) editMacrosOrProfiles(() => macro.steps = recorded.steps);
      else showError(`The macro “${recorded.name}” is gone, so the recording was dropped`);
    }
  },

  profiles({data}) {
    const openName = currentProfile()?.name;
    const openVersion = currentVersion()?.name;
    profiles = readProfiles(data);
    profileIndex = Math.max(0, profiles.findIndex(profile => profile.name == openName));
    openDefaultVersion();
    if (currentProfile()?.name == openName) {
      versionIndex = currentProfile()?.versions.findIndex(({name}) => name == openVersion) ?? -1;
    }
    savedProfiles = JSON.stringify(profileFile());
    previewKey = '';
    makeBaseline('profiles');
    draw();
  },

  // ---- Saved themes

  themes({names}) {
    const open = $('themes').value;
    const title = names.length ? 'Open a theme…' : 'No saved themes yet';
    $('themes').replaceChildren(new Option(title, ''), ...names.map(name => new Option(name, name)));
    $('themes').value = names.includes(open) ? open : '';
    $('delete').disabled = !$('themes').value;
    refreshProfileTheme();
  },

  loaded({name, look, edit}) {
    if (edit) return startEditing(name, look);
    leaveOtherTab();
    openTheme(look);
    restartPreview = true;
    showThemeName(name);
    draw();
    show();
    settle();
  },

  saved({name, quiet}) {
    sentSaves.delete(name);
    if (editing?.name == name) {
      stopEditing();
    } else if (quiet) {
      refreshProfileTheme();
    } else {
      showThemeName(name);
    }
  },

  // The file changed since it was opened or saved here, so it was not replaced.
  conflict({name}) {
    const save = sentSaves.get(name);
    sentSaves.delete(name);
    if (!save) return;
    const question = `The saved theme "${name}" was changed by another program. Replace it?`;
    if (confirm(question)) saveTheme({...save, force: true});
  },

  deleted({name}) {
    $('name').value = '';
    const users = profiles.flatMap(profile => [profile, ...profile.versions])
      .filter(part => part.theme == name);
    if (users.length) editMacrosOrProfiles(() => users.forEach(part => part.theme = ''));
  },

  // ---- Answers to the Profiles tab

  peek({look}) {
    previewed = readTheme(look).theme;
  },
  programs({list}) {
    listPrograms(list);
  },
  action({value}) {
    putShortcutOnKey(value);
  },

  // ---- Save to keyboard

  store({summary, undo}) {
    openStorageDialog(summary, undo);
  },
  stored({text, failed}) {
    showStored(text, failed);
  },

  error({text}) {
    if ($('storage').open) showStored(text, true);
    else if (shortcutTarget) showShortcutHint(text);
    else showError(text);
  },
};

// The profile on screen may use a theme that was just saved or deleted.
function refreshProfileTheme() {
  if (view != 'profile') return;
  draw();
  previewProfile(true);
}

function host(message) {
  MESSAGES[message.type]?.(message);
}

// ---- Startup

// The wordmark is laid out from keycaps.
$('mark').innerHTML = WORDMARK.map((letter, n) => [...letter].map((on, i) => {
  const x = n * 14 + i % 3 * 4;
  const y = Math.floor(i / 3) * 4;
  return on == '1' ? `<rect x="${x}" y="${y}" width="3.5" height="3.5"/>` : '';
}).join('')).join('');
$('mark').setAttribute('viewBox', '0 0 53.5 19.5');

post({do: 'start'});
