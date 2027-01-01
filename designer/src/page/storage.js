// "Save to keyboard": stores a simple version of the usual theme and side keys in the
// keyboard itself, for the sign-in screen, other computers, or when g815d is not running.

// Writing takes a few seconds, and nothing else should be started meanwhile.
function drawStorageButtons(busy) {
  for (const id of ['ssave', 'sundo', 'scancel']) $(id).disabled = busy;
}

$('store').onclick = () => post({do: 'store preview'});

function openStorageDialog(summary, canUndo) {
  $('slines').replaceChildren(...summary.map(line => element('li', {textContent: line})));
  $('sresult').textContent = '';
  $('ssave').hidden = false;
  $('sundo').hidden = !canUndo;
  $('scancel').textContent = 'Cancel';
  drawStorageButtons(false);
  if (!$('storage').open) $('storage').showModal();
}

function startStoring(undo) {
  drawStorageButtons(true);
  $('sresult').textContent = 'Writing. Leave the keyboard plugged in…';
  post({do: 'store', undo});
}
$('ssave').onclick = () => startStoring(false);
$('sundo').onclick = () => startStoring(true);
$('scancel').onclick = () => $('storage').close();
// Escape must not hide what is still going on.
$('storage').addEventListener('cancel', event => {
  if ($('scancel').disabled) event.preventDefault();
});

function showStored(text, failed) {
  $('sresult').textContent = failed ? `Not saved: ${text}` : text;
  $('ssave').hidden = !failed;
  $('scancel').textContent = 'Close';
  drawStorageButtons(false);
}
