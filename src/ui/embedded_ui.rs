pub(super) const EMBEDDED_UI: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Engine Settings</title>
<style>
body { font-family: system-ui, sans-serif; max-width: 44rem; margin: 2rem auto; padding: 0 1rem; line-height: 1.4; }
h1 { font-size: 1.4rem; }
fieldset { border: 1px solid #bbb; padding: 1rem; margin: 0 0 1.5rem; }
.row { display: flex; gap: 0.5rem; align-items: center; margin: 0.5rem 0; }
.row input[type=text] { flex: 1; min-width: 0; }
.row label { min-width: 7rem; }
#browser { border: 1px solid #bbb; padding: 0.75rem; margin: 0.5rem 0; }
#browser ul { list-style: none; padding-left: 1rem; max-height: 16rem; overflow: auto; }
#browser li button { background: none; border: 0; color: #0645ad; cursor: pointer; padding: 0.1rem 0; text-align: left; }
#browser-path { font-family: monospace; word-break: break-all; }
dl { display: grid; grid-template-columns: max-content 1fr; gap: 0.25rem 1rem; }
dt { font-weight: 600; }
dd { margin: 0; word-break: break-all; }
.build-warning { border: 1px solid #b45309; background: #fff7ed; color: #7c2d12; padding: 0.75rem 1rem; border-radius: 6px; margin-bottom: 1.5rem; }
.build-warning code { font-family: monospace; }
</style>
</head>
<body>
<div class="build-warning" role="alert">
<strong>Engine Settings UI build failed.</strong> The React build was not found, so this built-in fallback is being shown. Run <code>scripts/build-ui.sh</code> or <code>scripts/install.sh</code> to rebuild it.
</div>
<h1>Engine Settings</h1>
<fieldset>
<legend>Engine Configuration</legend>
<form id="config">
<div class="row">
<label for="clip_dir">Clip Folder</label>
<input id="clip_dir" name="clip_dir" type="text" placeholder="/home/user/Videos/clips">
<button id="browse" type="button">Browse</button>
</div>
<div id="browser" hidden>
<div id="browser-path"></div>
<ul id="browser-list"></ul>
<button id="browser-use" type="button">Use This Folder</button>
</div>
<div class="row">
<label for="clip">Selected Clip</label>
<input id="clip" name="clip" type="text" placeholder="All clips in the folder">
</div>
<div class="row">
<label for="mute">Mute</label>
<input id="mute" name="mute" type="checkbox">
</div>
<div class="row">
<label for="fit_mode">Fit Mode</label>
<select id="fit_mode" name="fit_mode">
<option value="cover">cover</option>
</select>
</div>
<div class="row">
<button type="submit">Save</button>
<span id="save-state"></span>
</div>
</form>
</fieldset>
<fieldset>
<legend>Engine Status</legend>
<dl>
<dt>Playable clip count</dt>
<dd id="playable">-</dd>
<dt>Skipped files</dt>
<dd id="skipped">-</dd>
<dt>Current Wallpaper Clip</dt>
<dd id="current">-</dd>
</dl>
</fieldset>
<script>
const token = new URLSearchParams(location.search).get('token') || '';
const configForm = document.getElementById('config');
const clipDir = document.getElementById('clip_dir');
const clip = document.getElementById('clip');
const mute = document.getElementById('mute');
const fitMode = document.getElementById('fit_mode');
const saveState = document.getElementById('save-state');
const browser = document.getElementById('browser');
const browserPath = document.getElementById('browser-path');
const browserList = document.getElementById('browser-list');
const browserUse = document.getElementById('browser-use');
let browsing = null;

async function api(path, options) {
  const url = new URL(path, location.origin);
  url.searchParams.set('token', token);
  const response = await fetch(url, options);
  const data = await response.json().catch(() => ({}));
  if (!response.ok) {
    throw new Error(data.error || ('HTTP ' + response.status));
  }
  return data;
}

async function loadConfig() {
  try {
    const config = await api('/api/config');
    clipDir.value = config.clip_dir || '';
    clip.value = config.clip || '';
    mute.checked = !!config.mute;
    fitMode.value = config.fit_mode || 'cover';
  } catch (err) {
    saveState.textContent = err.message;
  }
}

async function loadStatus() {
  try {
    const status = await api('/api/status');
    document.getElementById('playable').textContent = String(status.playable_clip_count);
    document.getElementById('skipped').textContent = status.skipped_files.length
      ? status.skipped_files.join(', ')
      : 'none';
    document.getElementById('current').textContent = status.current_clip || 'none';
  } catch (err) {
    document.getElementById('playable').textContent = err.message;
  }
}

function makeDirectoryButton(label, path, navigate) {
  const button = document.createElement('button');
  button.type = 'button';
  button.textContent = label;
  button.addEventListener('click', () => navigate(path));
  const item = document.createElement('li');
  item.appendChild(button);
  return item;
}

async function loadDirectories(path) {
  try {
    const listing = await api('/api/fs' + (path ? '?path=' + encodeURIComponent(path) : ''));
    browsing = listing.path;
    browserPath.textContent = listing.path;
    browserList.replaceChildren();
    if (listing.parent) {
      browserList.appendChild(makeDirectoryButton('..', listing.parent, loadDirectories));
    }
    for (const directory of listing.directories) {
      browserList.appendChild(
        makeDirectoryButton(directory.name + '/', directory.path, loadDirectories)
      );
    }
  } catch (err) {
    browsing = null;
    browserPath.textContent = err.message;
    browserList.replaceChildren();
  }
}

document.getElementById('browse').addEventListener('click', () => {
  browser.hidden = false;
  loadDirectories(clipDir.value || null);
});

browserUse.addEventListener('click', () => {
  if (browsing) {
    clipDir.value = browsing;
    browser.hidden = true;
  }
});

configForm.addEventListener('submit', async (event) => {
  event.preventDefault();
  saveState.textContent = 'Saving...';
  try {
    await api('/api/config', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        clip_dir: clipDir.value || null,
        clip: clip.value.trim() || null,
        mute: mute.checked,
        fit_mode: fitMode.value,
      }),
    });
    saveState.textContent = 'Saved';
    loadStatus();
  } catch (err) {
    saveState.textContent = err.message;
  }
});

loadConfig();
loadStatus();
setInterval(loadStatus, 1500);
</script>
</body>
</html>
"##;
