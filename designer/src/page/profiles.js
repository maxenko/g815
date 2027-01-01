// The Profiles tab: programs with a theme and side keys of their own, and the versions of a
// profile. Also the window that asks for a shortcut, and editing a profile's theme.

const currentProfile = () => profiles[profileIndex];
const currentVersion = () => currentProfile()?.versions[versionIndex];
// What the controls change: the profile itself, or the version of it that is open.
const openProfileOrVersion = () => currentVersion() || currentProfile();
// A version without a theme uses the profile's.
const themeInUse = () => openProfileOrVersion()?.theme || currentProfile()?.theme || '';
const savedThemeNames = () => [...$('themes').options].slice(1).map(option => option.value);

// ---- Reading and saving profiles.toml

const readProfiles = data => (data.profiles || []).map(profile => ({
  name: profile.name || profile.program,
  program: profile.program,
  theme: profile.theme || '',
  background: !!profile.background,
  default: profile.default || '',
  keys: profile.keys || {},
  versions: (profile.versions || []).map(version => ({
    name: version.name,
    theme: version.theme || '',
    keys: version.keys || {},
  })),
}));

function profileFile() {
  // A macro without steps is not in macros.toml yet, so a side key must not name it.
  const unfinished = new Set(macros.list.filter(macro => !isUsable(macro)).map(macro => macro.name));
  const sideKeys = tables => {
    const kept = {};
    for (const bank of ['all', ...BANKS]) {
      for (const [key, action] of Object.entries(tables[bank] || {})) {
        if (!unfinished.has(action)) (kept[bank] ??= {})[key] = action;
      }
    }
    return kept;
  };
  const list = profiles.filter(profile => profile.program).map(profile => {
    const {name, program, theme, background} = profile;
    const entry = {name, program, theme, background, default: profile.default, keys: sideKeys(profile.keys)};
    if (profile.versions.length) {
      entry.versions = profile.versions.map(({name, theme, keys}) => ({name, theme, keys: sideKeys(keys)}));
    }
    return entry;
  });
  return {profiles: list};
}

let savedProfiles = '';        // as last loaded or saved, to skip saves that change nothing

function saveProfiles() {
  const data = profileFile();
  const text = JSON.stringify(data);
  if (text == savedProfiles) return;
  savedProfiles = text;
  post({do: 'profiles', data});
}

// ---- Showing the profile's theme, in this window only

let previewed = null;          // the theme that is shown
let previewKey = '';           // what was last asked for, to ask once

function previewProfile(again) {
  const name = themeInUse();
  const look = themeFile();
  const key = JSON.stringify([name, name ? '' : look]);
  if (!again && key == previewKey) return;
  previewKey = key;
  post({do: 'peek', name, look});
}

// ---- Drawing the tab

function drawProfileTab() {
  const profile = currentProfile();
  document.querySelectorAll('.pro').forEach(e => e.hidden = !profile);
  $('paddgo').disabled = !$('padd').value;
  if (profile) {
    $('plist').replaceChildren(...profiles.map(({name}, i) => new Option(name, i)));
    $('plist').value = profileIndex;
    setUnlessTyping('pname', profile.name);
    setUnlessTyping('pprog', profile.program);
    $('pback').checked = profile.background;
    drawVersions(profile);
    drawProfileTheme(profile);
    drawSideKeys($('pgrid'), (bank, key) => profileSideKey(profile, currentVersion(), bank, key));
  }
  previewProfile();
}

function drawVersions(profile) {
  versionIndex = Math.min(versionIndex, profile.versions.length - 1);
  const version = currentVersion();
  const option = (title, name, index) =>
    new Option(title + (profile.default == name ? ' (default)' : ''), index);
  $('vlist').replaceChildren(
    option('Main', '', -1),
    ...profile.versions.map(({name}, i) => option(name, name, i)),
  );
  $('vlist').value = versionIndex;
  $('vname').hidden = $('vdel').hidden = !version;
  if (version) setUnlessTyping('vname', version.name);
  $('vdef').disabled = profile.default == (version?.name || '');
}

function drawProfileTheme(profile) {
  const version = currentVersion();
  const {theme: chosen} = openProfileOrVersion();
  const names = savedThemeNames();
  // A theme that is gone stays in the list, so the choice is not lost.
  if (chosen && !names.includes(chosen)) names.push(chosen);
  $('ptheme').replaceChildren(
    new Option(version ? 'Same as Main' : 'My usual theme', ''),
    ...names.map(name => new Option(name, name)),
  );
  $('ptheme').value = chosen;
  const isMains = version && !version.theme && profile.theme;
  $('pedit').textContent = isMains ? 'Edit Main’s theme' : 'Edit this theme';
  $('pedit').disabled = !themeInUse();
}

// Entries in a side key's list that are not macros. No macro can have these names.
const NEW_SHORTCUT = '\u0001new';
const CURRENT_ACTION = '\u0001now';

// A side key's list: as usual, its own shortcut, a new shortcut, or a macro.
function profileSideKey(profile, version, bank, key) {
  const tables = (version || profile).keys;
  const action = tables[bank]?.[key];
  const macroNames = macros.list.filter(isUsable).map(macro => macro.name);
  const isOther = action != null && !macroNames.includes(action);
  const setAction = value => editMacrosOrProfiles(() => {
    const table = tables[bank] ??= {};
    if (value) table[key] = value;
    else delete table[key];
  });
  const askForShortcut = () => {
    draw();   // the list goes back to what is set now
    openShortcutDialog({profile, version, bank, key}, isOther ? action : null);
  };

  const list = element('select', {
    className: (action ? 'set' : '') + (isMacro(actionInProfile(bank, key)) ? ' macro' : ''),
    title: `${bank} ${key}: ${action ? describeAction(action) : 'not set here'}`,
  },
  new Option(inheritedText(profile, version, bank, key), ''),
  ...(isOther ? [new Option(describeAction(action), CURRENT_ACTION)] : []),
  new Option(isOther ? 'Change shortcut…' : 'Shortcut…', NEW_SHORTCUT),
  ...macroNames.map(name => new Option('▶ ' + name, name)));
  const current = isOther ? CURRENT_ACTION : action || '';
  list.value = current;
  list.dataset.key = `profile-${bank}-${key}`;
  list.setAttribute('aria-label', `${bank} ${key}`);

  // Arrow keys and letters change a closed list at once, so passing "Shortcut…" that way
  // must not open a window. Enter does, as does a click.
  let isPassing = false;
  list.onpointerdown = () => isPassing = false;
  list.onkeydown = event => {
    const opensList = event.altKey || event.key == ' ' || event.key == 'F4';
    isPassing = !opensList && event.key != 'Enter';
    if (event.key == 'Enter' && list.value == NEW_SHORTCUT) {
      event.preventDefault();
      askForShortcut();
    }
  };
  list.onblur = () => {
    if (list.value == NEW_SHORTCUT) list.value = current;
  };
  list.onchange = () => {
    if (list.value == NEW_SHORTCUT) {
      if (!isPassing) askForShortcut();
    } else if (list.value != CURRENT_ACTION) {
      setAction(list.value);
    }
  };
  return list;
}

// What a side key does while the open profile or version is on.
function actionInProfile(bank, key) {
  for (const owner of [currentVersion(), currentProfile()]) {
    const action = owner?.keys[bank]?.[key] ?? owner?.keys.all?.[key];
    if (action) return action;
  }
  return usualAction(bank, key);
}

// What a side key does when the open profile or version does not set it.
function inheritedText(profile, version, bank, key) {
  const forAllBanks = (version || profile).keys.all?.[key];
  if (forAllBanks) return describeAction(forAllBanks);
  const fromMain = version && (profile.keys[bank]?.[key] ?? profile.keys.all?.[key]);
  if (fromMain) return `Main (${describeAction(fromMain)})`;
  const usual = usualAction(bank, key);
  return `usual (${usual ? describeAction(usual) : 'nothing'})`;
}

// ---- Profiles

function addProfile(name, program, theme = '') {
  editMacrosOrProfiles(() => {
    profiles.push({
      name: freeName(name, profiles.map(profile => profile.name)),
      program: program.toLowerCase(),
      theme,
      background: false,
      default: '',
      keys: {},
      versions: [],
    });
    profileIndex = profiles.length - 1;
    versionIndex = -1;
  });
}
const withoutExe = program => program.replace(/\.exe$/i, '');

// A ready-made profile brings its theme, unless there is one by that name already.
function addReadyProfile(name) {
  const {program, look} = READY_PROFILES[name];
  const existing = savedThemeNames().find(known => known.toLowerCase() == name.toLowerCase());
  if (!existing) saveTheme({name, look, quiet: true});
  addProfile(name, program, existing || name);
}

function listPrograms(list) {
  const chosen = $('padd').value;
  $('padd').replaceChildren(
    new Option('a running program…', ''),
    ...list.map(([program, title]) => new Option(`${program} – ${title.slice(0, 50)}`, program)),
    ...Object.keys(READY_PROFILES).map(name => new Option(`${name} (ready-made)`, 'ready:' + name)),
  );
  $('padd').value = chosen;
  if ($('padd').selectedIndex < 0) $('padd').value = '';
  $('paddgo').disabled = !$('padd').value;
}

$('padd').onchange = () => $('paddgo').disabled = !$('padd').value;
$('paddgo').onclick = () => {
  const chosen = $('padd').value;
  $('padd').value = '';
  if (chosen.startsWith('ready:')) addReadyProfile(chosen.slice('ready:'.length));
  else if (chosen) addProfile(withoutExe(chosen), chosen);
};
$('pfile').onchange = event => {
  const file = event.target.files[0];
  event.target.value = '';
  if (file) addProfile(withoutExe(file.name), file.name);
};

function openDefaultVersion() {
  const profile = currentProfile();
  versionIndex = profile ? profile.versions.findIndex(({name}) => name == profile.default) : -1;
}
$('plist').onchange = event => {
  profileIndex = +event.target.value;
  openDefaultVersion();
  draw();
};
$('pname').onchange = event => {
  const name = event.target.value.trim();
  event.target.blur();
  if (name) editMacrosOrProfiles(() => currentProfile().name = name);
  else draw();
};
$('pprog').onchange = event => {
  // A whole path may be pasted; only the file name counts.
  const program = event.target.value.trim().split(/[\\/]/).at(-1).toLowerCase();
  event.target.blur();
  if (!program) return draw();
  editMacrosOrProfiles(() => {
    currentProfile().program = program.includes('.') ? program : program + '.exe';
  });
};
$('pback').onchange = event => editMacrosOrProfiles(() => {
  currentProfile().background = event.target.checked;
});
$('ptheme').onchange = event => editMacrosOrProfiles(() => {
  openProfileOrVersion().theme = event.target.value;
});
$('pdel').onclick = () => editMacrosOrProfiles(() => {
  profiles.splice(profileIndex, 1);
  profileIndex = Math.max(0, profileIndex - 1);
  openDefaultVersion();
});

// ---- Versions

// A free name for a version. "Main" is what the profile itself is called.
function freeVersionName(name, version) {
  const others = currentProfile().versions.filter(other => other != version);
  return freeName(name, ['Main', ...others.map(other => other.name)]);
}

$('vlist').onchange = event => {
  versionIndex = +event.target.value;
  draw();
};
$('vadd').onclick = () => {
  editMacrosOrProfiles(() => {
    const from = currentVersion();
    const {versions} = currentProfile();
    versions.push({
      name: freeVersionName(from ? from.name + ' copy' : 'Version 1'),
      theme: from?.theme || '',
      keys: copy(from?.keys || {}),
    });
    versionIndex = versions.length - 1;
  });
  $('vname').focus();
  $('vname').select();
};
$('vname').onchange = event => {
  const version = currentVersion();
  const name = event.target.value.trim();
  event.target.blur();
  if (!version || !name) return draw();
  editMacrosOrProfiles(() => {
    const wasDefault = currentProfile().default == version.name;
    version.name = freeVersionName(name, version);
    if (wasDefault) currentProfile().default = version.name;
  });
};
$('vdel').onclick = () => editMacrosOrProfiles(() => {
  const [deleted] = currentProfile().versions.splice(versionIndex, 1);
  if (currentProfile().default == deleted.name) currentProfile().default = '';
  versionIndex = -1;
});
$('vdef').onclick = () => editMacrosOrProfiles(() => {
  currentProfile().default = currentVersion()?.name || '';
});

// ---- The window that asks what a side key should do

let shortcutTarget = null;     // the profile, version, bank and key it is open for
let shortcutKeys = [];         // the keys pressed so far while it records
const isListening = () => $('arec').classList.contains('on');
const showShortcutHint = text => $('ask').querySelector('.hint').textContent = text;

function openShortcutDialog(target, action) {
  const {profile, version, bank, key} = target;
  // The names too: if the file changes meanwhile, the profile is read anew.
  shortcutTarget = {...target, profileName: profile.name, versionName: version?.name};
  const owner = profile.name + (version ? ' / ' + version.name : '');
  $('ask').querySelector('h2').textContent = `${owner}: ${bank} ${key}`;
  const kind = action?.theme || (action?.text != null ? 'text' : action?.open ? 'open' : 'keys');
  $('akind').value = kind;
  $('avalue').value = typeof action == 'string' ? action : action?.[kind] ?? '';
  explainShortcutKind();
  $('ask').showModal();
  $(action?.theme ? 'akind' : 'avalue').focus();
}

// These need nothing typed.
const isThemeKind = kind => kind == 'next' || kind == 'previous';

function explainShortcutKind() {
  const kind = $('akind').value;
  $('arec').hidden = kind != 'keys';
  $('avalue').hidden = isThemeKind(kind);
  listenForShortcut(false);
  showShortcutHint({
    keys: 'Press Record and then the keys, or type them: ctrl+shift+t, f5, win+e, playpause, volumeup.',
    text: 'Typed out as it is, in any program.',
    open: 'A web address, or the path of a file, folder or program.',
    next: 'Goes through your saved themes in alphabetical order.',
    previous: 'Goes back through your saved themes.',
  }[kind]);
}

function listenForShortcut(on) {
  $('arec').classList.toggle('on', on);
  $('arec').textContent = on ? 'Press the keys…' : 'Record';
  if (!on) return;
  shortcutKeys = [];
  $('avalue').value = '';
  $('arec').focus();
}

// The program checks the shortcut first and answers with an `action` message.
function checkShortcut() {
  const kind = $('akind').value;
  if (isThemeKind(kind)) return post({do: 'action', value: {theme: kind}});
  const typed = $('avalue').value;
  const value = kind == 'text' ? typed : typed.trim();
  if (!value) {
    showShortcutHint('Fill this in first.');
  } else if (kind == 'keys' && macros.list.some(macro => macro.name == value)) {
    showShortcutHint('A macro has this name. Pick it in the list instead.');
  } else {
    post({do: 'action', value: kind == 'keys' ? value : {[kind]: value}});
  }
}

// Puts a checked action on the side key, in the profile and version the window names.
function putShortcutOnKey(action) {
  if (!shortcutTarget) return;
  const {profileName, versionName, bank, key} = shortcutTarget;
  const find = (list, item, name) => list.includes(item) ? item : list.find(other => other.name == name);
  const profile = find(profiles, shortcutTarget.profile, profileName);
  if (!profile) return showShortcutHint(`The profile “${profileName}” is gone.`);
  const version = versionName && find(profile.versions, shortcutTarget.version, versionName);
  if (versionName && !version) return showShortcutHint(`The version “${versionName}” is gone.`);
  $('ask').close();
  editMacrosOrProfiles(() => ((version || profile).keys[bank] ??= {})[key] = action);
}

$('akind').onchange = () => {
  $('avalue').value = '';
  explainShortcutKind();
};
$('arec').onclick = () => listenForShortcut(!isListening());
$('ask').addEventListener('keydown', event => {
  if (!isListening()) {
    if (event.key == 'Enter' && event.target == $('avalue')) {
      event.preventDefault();
      checkShortcut();
    }
    return;
  }
  event.preventDefault();
  event.stopPropagation();
  // A shortcut works with either side of Shift and the like.
  const name = keyNameOf(event.code)?.replace(/^[lr](?=ctrl|shift|alt|win)/, '');
  if (!name || event.repeat || shortcutKeys.includes(name)) return;
  shortcutKeys.push(name);
  $('avalue').value = shortcutKeys.join('+');
}, true);
$('ask').addEventListener('keyup', event => {
  if (!isListening() || !shortcutKeys.length) return;
  event.preventDefault();
  listenForShortcut(false);
  $('aok').focus();
}, true);
addEventListener('blur', () => listenForShortcut(false));
$('ask').onclose = () => {
  const {bank, key} = shortcutTarget;
  shortcutTarget = null;
  listenForShortcut(false);
  focusOn(`profile-${bank}-${key}`);
};
$('aok').onclick = checkShortcut;
$('ano').onclick = () => $('ask').close();

// ---- Editing a profile's theme in the usual tabs

// The usual theme waits in `editing` meanwhile.
function startEditing(name, look) {
  leaveOtherTab();
  editing = {name, home: JSON.stringify({theme, tab, frameIndex}), look: themeFile()};
  openTheme(look);
  restartPreview = true;
  forgetUndo();
  draw();
  show();
}

function stopEditing() {
  ({theme, tab, frameIndex} = JSON.parse(editing.home));
  editing = null;
  playing = tab == 'timeline';
  view = 'profile';
  forgetUndo();
  draw();
  show();
}

// The usual theme changed on disk, so that one comes back afterwards.
function replaceWaitingTheme(look) {
  const read = readTheme(look);
  editing.home = JSON.stringify({...read, frameIndex: 0});
  editing.look = copy(look || {color: MISSING_COLOR});
}

$('pedit').onclick = () => post({do: 'load', name: themeInUse(), edit: true});
// Editing ends only when the program says that the theme is saved.
$('done').onclick = () => saveTheme({name: editing.name, look: themeFile(), quiet: true});
$('drop').onclick = stopEditing;
