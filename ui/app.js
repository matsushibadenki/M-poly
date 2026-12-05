import './controls.js';
import { departPanel, glow, motion, moveKey, movePad, resetPanelMotion, reveal, stopMotion } from './motion.js';
import { renderPanel, tabs } from './panels.js';
import { translation } from './i18n.js';

const root = document.querySelector('#app');
const message = document.querySelector('#message');
const api = window.__TAURI__;
const appWindow = api?.webviewWindow?.getCurrentWebviewWindow();
const floating = appWindow?.label?.replace(/^panel-/, '');
const onlyPanel = Object.hasOwn(tabs, floating) ? floating : null;
const invoke = (name, args) => api.core.invoke(name, args);
const factory = ['Voltage Drift', 'Copper Ladder', 'Glass Current', 'Four Corners', 'Velvet Bloom', 'Circuit Steps'];
const layerNames = ['A', 'B', 'C', 'D'];

const view = { tab: onlyPanel ?? 'osc', layer: 0, envelope: 0, lfo: 0, octave: 0, bend: 0, wheel: 0, pedal: false };
const pending = new Map();
const held = new Map();
const panelTransfers = new Set();
let snapshot, pendingTimer, editChain = Promise.resolve(), audioChain = Promise.resolve(), syncBindings = [], refs = {};
let noticeTimer, output, keys = [], padHeld = false, padGesture = null, rendering = false, spaceDown = false;

const t = word => translation(snapshot?.preferences.language ?? (navigator.language.startsWith('ja') ? 'ja' :
  navigator.language.startsWith('zh') ? 'zh-CN' : 'en'), word);

function el(tag, className, ...children) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  node.append(...children);
  return node;
}
function heading(title, tools = []) {
  return el('div','section-head',el('h2','section-title',t(title)),el('div','section-tools',...tools));
}
function button(label, value, handler, className = '') {
  const node = el('button', className, value);
  node.type = 'button';
  node.setAttribute('aria-label', t(label));
  if (className.includes('icon-button')) node.title = t(label);
  node.addEventListener('click', handler);
  return node;
}
function info(text) {
  const badge = el('span','info','ⓘ');
  badge.tabIndex = 0;
  badge.title = t(text);
  badge.setAttribute('aria-label',t(text));
  return badge;
}
function valueAt(path) {
  if (pending.has(path)) return pending.get(path).value;
  const parts = path.split('.');
  if (parts[2] === 'lanes' && !Number.isNaN(Number(parts.at(-1)))) parts.splice(4,0,'steps');
  return parts.reduce((obj, key) => obj[key], snapshot.performance);
}
function bind(node, apply) {
  syncBindings.push({ node, apply });
  apply();
  return node;
}
function knob(path, label) {
  const node = el('alloy-knob');
  node.setAttribute('label', t(label));
  node.dataset.path = path;
  if (path === 'bpm') {
    node.displayRange = {min:40,max:240,step:2,encode:value => 40 + value * 2,decode:bpm => (bpm - 40) / 2};
  } else if (path.endsWith('.tune')) {
    node.displayRange = {min:-24,max:24,step:1,encode:value => Math.round((value - 50) * 0.48),decode:note => 50 + note / 0.48};
  } else if (path.endsWith('.fine')) {
    node.displayRange = {min:-35,max:35,step:1,encode:value => Math.round((value - 50) * 0.7),decode:cents => 50 + cents / 0.7};
  }
  node.setAttribute('value', Math.round(valueAt(path) * 100));
  node.addEventListener('input', () => edit(path, node.value / 100));
  return bind(node, () => {
    const value = Math.round(valueAt(path) * 100);
    if (node.input && node.value !== value) node.value = value;
    if (path === 'bpm') node.title = `${Math.round(40 + value * 2)} BPM`;
  });
}
function toggle(path, label) {
  const node = el('alloy-switch');
  node.setAttribute('label',t(label));
  node.dataset.path = path;
  node.setAttribute('value',String(Boolean(valueAt(path))));
  node.addEventListener('input', () => edit(path, Number(node.value)));
  return bind(node, () => {
    if (node.button) node.value = Boolean(valueAt(path));
  });
}
function selectControl(label, values, handler, order = values.keys()) {
  const select = el('select','control-select');
  select.setAttribute('aria-label', t(label));
  select.title = t(label);
  for (const i of order) {
    const option = el('option','',t(values[i]));
    option.value = String(i);
    select.append(option);
  }
  select.addEventListener('change', () => handler(Number(select.value)));
  return select;
}
function select(path, label, opts, offset = 0, order) {
  const node = selectControl(label, opts, i => edit(path, i / (opts.length - 1)), order);
  node.dataset.path = path;
  return bind(node, () => { const value = valueAt(path);
    node.value = String(pending.has(path) ? Math.round(value * (opts.length - 1)) : Number(value) - offset); });
}
function localSelect(label, opts, value, set) {
  const node = selectControl(label, opts, i => { set(i); renderEditor(); });
  node.value = String(value);
  return node;
}
function step(path, label) {
  const input = el('input','step-control');
  input.type = 'range';
  input.min = 0;
  input.max = 100;
  input.setAttribute('aria-label',label);
  input.dataset.path = path;
  input.addEventListener('input', () => edit(path, Number(input.value) / 100));
  return bind(input, () => {
    input.value = Math.round(valueAt(path) * 100);
    input.parentElement?.style.setProperty('--position', `${input.value / 100}`);
  });
}
function show(text, details = '') {
  clearTimeout(noticeTimer);
  message.hidden = false;
  message.textContent = t(text);
  message.title = details;
  reveal(message,{distance:6,duration:175,startOpacity:.65});
  noticeTimer = setTimeout(() => { message.hidden = true; },4000);
}
function failed(error) { show('Could not complete the operation.', String(error)); }

function edit(path, value) {
  pending.set(path, { value, sent: false });
  clearTimeout(pendingTimer);
  pendingTimer = setTimeout(flushEdits, 28);
}
function flushEdits() {
  clearTimeout(pendingTimer);
  const batch = [...pending.entries()].filter(([, entry]) => !entry.sent);
  for (const [, entry] of batch) entry.sent = true;
  for (const [path, entry] of batch) {
    editChain = editChain.then(async () => {
      try { apply(await invoke('edit', { path, value: entry.value })); }
      catch (error) { failed(error); }
      finally {
        if (pending.get(path) === entry) pending.delete(path);
        refresh();
      }
    });
  }
  return editChain;
}
async function command(name, args = {}) {
  try {
    await flushEdits();
    const next = await invoke(name, args);
    if (next?.performance) apply(next);
    return next;
  } catch (error) { failed(error); return undefined; }
}
function send(name, data) {
  audioChain = audioChain.then(() => invoke(name, data)).catch(failed);
  return audioChain;
}

function apply(next) {
  if (snapshot && next.revision < snapshot.revision) return;
  const before = snapshot;
  const isRecall = before && before.preset_revision !== next.preset_revision;
  const dials = isRecall ? captureDials() : [];
  snapshot = next;
  if (before?.preferences.language !== next.preferences.language || !root.childElementCount) render();
  else if (!onlyPanel && before.docked_out.join() !== next.docked_out.join()) updateDockedTabs(before);
  refresh();
  if (isRecall) rotateDials(dials);
}

function captureDials() {
  return [...root.querySelectorAll('alloy-knob')].map(knob => {
    const offset = parseFloat(knob.face.style.getPropertyValue('--dial-offset')) || 0;
    return [knob,knob.value * 2.7 + offset];
  });
}

function rotateDials(dials) {
  glow(refs.preset?.closest('.preset-display'),.35);
  for (const [knob,previous] of dials) {
    if (!knob.isConnected) continue;
    const offset = previous - knob.value * 2.7;
    if (Math.abs(offset) > .1) motion(knob.face,{ '--dial-offset': [`${offset}deg`, '0deg'], duration:235 });
  }
}
function refresh() {
  if (!snapshot || rendering) return;
  document.documentElement.dataset.theme = snapshot.preferences.theme;
  syncBindings = syncBindings.filter(({node}) => node.isConnected);
  for (const binding of syncBindings) binding.apply();
  if (refs.preset) {
    const current = snapshot.selected ? `u:${snapshot.selected}` : `f:${snapshot.performance.preset}`;
    const saved = JSON.stringify(snapshot.saved);
    if (refs.preset.dataset.saved !== saved) {
      refs.preset.replaceChildren(groupOptions('Factory', factory.map((name,i) => [`f:${i}`,name])));
      if (snapshot.saved.length) refs.preset.append(groupOptions('User',snapshot.saved.map(name => [`u:${name}`,name])));
      refs.preset.dataset.saved = saved;
    }
    refs.preset.value = current;
    refs.dirty.hidden = !snapshot.dirty;
  }
}
function groupOptions(label, options) {
  const group = el('optgroup');
  group.label = t(label);
  options.forEach(([value, label]) => { const option = el('option','',label); option.value = value; group.append(option); });
  return group;
}
function loadSound(value) {
  if (!value) return;
  releaseAll();
  command('load', value.startsWith('u:') ? { user: value.slice(2) } : { factory: Number(value.slice(2)) });
}
function cyclePreset(direction) {
  const index = (refs.preset.selectedIndex + direction + refs.preset.options.length) % refs.preset.options.length;
  loadSound(refs.preset.options[index].value);
}
function topBar() {
  const brand = el('div','brand',el('span','brand-mark',el('i'),el('i'),el('i'),el('i')),el('div','brand-text',
    el('h1','','M-poly'),el('span','brand-caption',t('Analog modeling'))));
  const select = el('select','preset-select');
  select.setAttribute('aria-label',t('Choose a Performance to load'));
  select.addEventListener('change',() => loadSound(select.value));
  refs.preset = select;
  refs.dirty = el('span','dirty','●');
  refs.dirty.hidden = true;
  const preset = el('div','preset-block',
    button('Previous sound','‹',() => cyclePreset(-1),'icon-button'),
    el('label','preset-display',el('span','preset-caption',t('Performance')), select, refs.dirty),
    button('Next sound','›',() => cyclePreset(1),'icon-button'));
  return el('header','top-bar',brand,preset,el('div','toolbar',
    button('Save sound','↓',saveDialog,'icon-button'),
    button('Settings','⚙',settingsDialog,'icon-button'),
    button('Panic','■', () => { releaseAll(); send('panic_notes'); },'icon-button panic-button')));
}

function layerStrip(compact = false) {
  const layers = el('div',compact ? 'layers compact-layers' : 'layers');
  for (const [i, name] of layerNames.entries()) {
    const path = `layers.${i}.on`;
    const pick = el('button','layer-pick',el('span','layer-indicator'),name);
    pick.type = 'button';
    pick.setAttribute('aria-label',`${t('Layer')} ${name}`);
    pick.addEventListener('click', () => { view.layer = i; renderEditor(); refresh(); });
    bind(pick, () => {
      pick.setAttribute('aria-pressed',String(view.layer === i));
      pick.dataset.active = String(valueAt(path));
    });
    if (compact) { layers.append(pick); continue; }
    const power = button(`${t('Layer')} ${name} · ${t('On')}`,'⏻',() => {
      const on = !valueAt(path);
      edit(path, Number(on)); refresh();
    },'layer-power');
    bind(power, () => power.setAttribute('aria-pressed', String(valueAt(path))));
    layers.append(el('div','layer-strip',pick,power));
  }
  return layers;
}
function performance() {
  return el('section','rail-section',heading('Layers'),layerStrip(),
    el('div','performance-selectors',
      el('label','field',el('span','field-label',t('Layer rotate')),select('rotate','Layer rotate',['Stack','Cycle','Random'])),
      el('label','field',el('span','field-label',t('Arpeggiator')),select('arp','Arpeggiator',['Off','Up','Down','Up/down']))),
    el('div','rail-knobs',knob(`layers.${view.layer}.level`,'Level'),knob('bpm','Tempo')));
}
function xyPad() {
  const pad = el('div','xy-pad');
  const point = el('i','xy-point');
  pad.append(el('span','axis-x','X'),el('span','axis-y','Y'),point);
  pad.tabIndex = 0;
  pad.setAttribute('role','group');
  pad.setAttribute('aria-label',t('XY pad'));
  refs.point = point;
  const put = (x,y,vx,vy,held) => {
    movePad(point,x,y,true);
    send('pad',{x,y,vx,vy,held});
  };
  const updateGesture = (event, start) => {
    const rect = pad.getBoundingClientRect();
    const x = Math.max(-1,Math.min(1,2 * (event.clientX - rect.x) / rect.width - 1));
    const y = Math.max(-1,Math.min(1,1 - 2 * (event.clientY - rect.y) / rect.height));
    const now = performanceNow();
    const seconds = Math.max(0.01,(now - (padGesture?.now ?? now)) / 1000);
    const vx = start ? 0 : (x - padGesture.x) / seconds;
    const vy = start ? 0 : (y - padGesture.y) / seconds;
    padGesture = { x,y,vx,vy,now,id:event.pointerId };
    return padGesture;
  };
  let lastDispatch = 0;
  pad.addEventListener('pointerdown', event => {
    if (!event.isPrimary || event.button !== 0) return;
    event.preventDefault();
    pad.setPointerCapture(event.pointerId);
    padHeld = true;
    const {x,y} = updateGesture(event,true);
    put(x,y,0,0,true);
  });
  pad.addEventListener('pointermove', event => {
    if (padGesture?.id !== event.pointerId) return;
    const {x,y,now} = updateGesture(event,false);
    if (now - lastDispatch > 22) { lastDispatch = now; put(x,y,0,0,true); }
  });
  const release = event => {
    if (padGesture?.id !== event.pointerId) return;
    const {x,y,vx,vy,now} = padGesture;
    const fade = Math.max(0,1 - (performanceNow() - now) / 100);
    padHeld = false;
    padGesture = null;
    put(x,y,vx * fade,vy * fade,false);
  };
  pad.addEventListener('lostpointercapture',release);
  pad.addEventListener('pointerup',release);
  pad.addEventListener('keydown',event => {
    const delta = {ArrowLeft:[-1,0],ArrowRight:[1,0],ArrowUp:[0,1],ArrowDown:[0,-1]}[event.key];
    if (!delta) return;
    event.preventDefault();
    const [x,y] = output?.pad ?? [0,0];
    put(Math.max(-1,Math.min(1,x + delta[0] * 0.24)),Math.max(-1,Math.min(1,y + delta[1] * 0.24)),0,0,false);
  });
  return el('section','rail-section xy-section',heading('XY physics',[
    info('Drag or flick. X shifts cutoff, Y shifts resonance. Arrow keys move the point.'),
  ]),el('div','xy-controls',pad,el('div','rail-knobs',knob('xy','Depth'))));
}
function performanceNow() { return window.performance.now(); }
function miniScope() {
  const canvas = el('canvas','scope-preview');
  canvas.width = 192;
  canvas.height = 96;
  canvas.setAttribute('aria-hidden','true');
  refs.scopeTrace = canvas.getContext('2d');
  refs.scopeCanvas = canvas;
  const expand = el('span','scope-expand','↗');
  expand.setAttribute('aria-hidden','true');
  const open = button('Open oscilloscope',canvas,() => command('scope',{ title:t('Oscilloscope') }),'scope-button');
  open.title = t('Open oscilloscope');
  open.append(expand);
  return open;
}

function paintScope(samples) {
  const ctx = refs.scopeTrace;
  if (!ctx) return;
  const {width,height} = refs.scopeCanvas;
  const values = samples?.length > 1 ? samples : [0,0];
  const theme = snapshot.preferences.theme;
  if (refs.scopeTheme !== theme) {
    refs.scopeTheme = theme;
    ctx.strokeStyle = getComputedStyle(refs.scopeCanvas).getPropertyValue('--scope-trace').trim();
    ctx.lineWidth = theme === 'white' ? 2.4 : 2.1;
    ctx.lineJoin = 'round';
  }
  ctx.clearRect(0,0,width,height);
  ctx.beginPath();
  values.forEach((value,index) => {
    const x = 7 + index * (width - 14) / (values.length - 1);
    const y = height * (0.5 - Math.max(-1,Math.min(1,value * 2.8 / 127)) * 0.42);
    if (index === 0) ctx.moveTo(x,y);
    else ctx.lineTo(x,y);
  });
  ctx.stroke();
}

function monitor() {
  refs.meter = el('alloy-level-meter');
  refs.voice = el('output','readout','00 / 32');
  refs.rate = el('output','readout','— kHz');
  refs.status = button('Restart audio','',() => { releaseAll(); command('restart_audio'); },'status-light');
  return el('aside','output-rail',el('section','rail-section output-section',
    heading('Output',[refs.status]),
    el('div','meter-wrap',refs.meter),
    el('dl','readout-pairs',el('dt','',t('Voices')),el('dd','',refs.voice),el('dt','',t('Audio')),el('dd','',refs.rate)),
    el('div','rail-knobs',knob('volume','Volume')),
    miniScope()));
}

function keepEditorScrollInside(event) {
  if (!event.cancelable || event.ctrlKey || event.deltaY === 0) return;
  const content = refs.editorContent;
  if (!content) return;
  // WebKit can chain wheel input from panes that have no scroll range.
  const available = event.deltaY < 0 ? content.scrollTop : content.scrollHeight - content.clientHeight - content.scrollTop;
  if (!content.contains(event.target) || available < 1) event.preventDefault();
}

async function transferPanel(panel, floating) {
  if (panelTransfers.has(panel)) return;
  panelTransfers.add(panel);
  const isNewFloat = floating && !snapshot.docked_out.includes(panel);
  const source = onlyPanel ? refs.editor : isNewFloat ? refs.editorContent : null;
  try {
    await flushEdits();
    if (source?.isConnected) await departPanel(source,floating ? 10 : -10);
    const next = await invoke('panel',{panel,floating,title:t(tabs[panel])});
    if (next) apply(next);
  } catch (error) {
    failed(error);
  } finally {
    if (source?.isConnected) resetPanelMotion(source);
    panelTransfers.delete(panel);
  }
}

function updateDockedTabs(before) {
  const wasFloating = before.docked_out.includes(view.tab);
  const floated = snapshot.docked_out.includes(view.tab);
  if (wasFloating !== floated) {
    const restoreFocus = refs.editor.contains(document.activeElement);
    renderEditor(true,floated ? -10 : 12);
    if (restoreFocus) refs.editor.querySelector('.edit-tab[aria-pressed="true"]')?.focus({preventScroll:true});
    return;
  }
  for (const tab of refs.editor.querySelectorAll('.edit-tab')) {
    const floating = snapshot.docked_out.includes(tab.dataset.panel);
    if (floating === (tab.dataset.floating === 'true')) continue;
    if (floating) tab.dataset.floating = 'true';
    else delete tab.dataset.floating;
    glow(tab,.35);
  }
}

function renderEditor(animatePanel = true, across = 0) {
  if (!refs.editor) return;
  stopMotion(refs.editorContent);
  refs.editor.replaceChildren();
  if (refs.performance && view.layer !== refs.performanceLayer) {
    const next = performance();
    refs.performance.replaceWith(next);
    refs.performance = next;
    refs.performanceLayer = view.layer;
  }
  const {tab} = view;
  const floated = !onlyPanel && snapshot.docked_out.includes(tab);
  const open = () => transferPanel(tab,true);
  const action = onlyPanel ? button('Dock panel','▣',() => transferPanel(tab,false),'icon-button') :
    button(floated ? 'Show panel' : 'Float panel','↗',open,'icon-button');
  if (!onlyPanel) {
    const tabsNav = el('nav','edit-tabs');
    tabsNav.setAttribute('aria-label',t('Panel dock'));
    for (const [id, title] of Object.entries(tabs)) {
      const pick = button(title,t(title),() => {
        if (view.tab === id) return;
        const restoreFocus = document.activeElement === pick;
        view.tab = id;
        renderEditor();
        if (restoreFocus) refs.editor.querySelector('.edit-tab[aria-pressed="true"]')?.focus({preventScroll:true});
      },'edit-tab');
      pick.setAttribute('aria-pressed',String(id === tab));
      pick.dataset.panel = id;
      if (snapshot.docked_out.includes(id)) pick.dataset.floating = 'true';
      tabsNav.append(pick);
    }
    refs.editor.append(tabsNav);
  }
  const content = el('div','edit-content');
  refs.editorContent = content;
  refs.editor.append(el('div','editor-bar',el('div','editor-context',el('h2','section-title',t(tabs[tab])),
    onlyPanel ? layerStrip(true) : el('span','layer-current',layerNames[view.layer])),action),content);
  if (floated) {
    content.append(el('div','docked-placeholder',el('span','dock-glyph','↗'),el('p','',t('Panel is floating')),
      button('Show panel',t('Show panel'),open,'action-button')));
  } else {
    renderPanel(tab,{ el,t,layer:view.layer,knob,select,toggle,localSelect,
      step:(path,label) => { const input=step(path,label); return el('label','step',input,el('span','step-fill')); } },content,view);
  }
  refresh();
  if (animatePanel) {
    reveal(content,across ? {across,distance:0,duration:205,startOpacity:.58} : undefined);
    glow(refs.editor.querySelector('.edit-tab[aria-pressed="true"]'));
  }
}

const qwerty = {
  KeyZ:0, KeyS:1, KeyX:2, KeyD:3, KeyC:4, KeyV:5, KeyG:6, KeyB:7, KeyH:8, KeyN:9, KeyJ:10, KeyM:11,
  KeyQ:12, Digit2:13, KeyW:14, Digit3:15, KeyE:16, KeyR:17, Digit5:18, KeyT:19, Digit6:20, KeyY:21, Digit7:22, KeyU:23,
};
const noteNames = ['C','C♯','D','D♯','E','F','F♯','G','G♯','A','A♯','B'];
const isBlack = note => noteNames[note % 12].endsWith('♯');
function play(id, note, velocity = 99) {
  const before = held.get(id);
  if (before === note) return;
  if (before != null) stop(id);
  if (note == null || note < 0 || note > 127) return;
  const already = [...held.values()].includes(note);
  held.set(id,note);
  if (!already) send('note',{key:note,velocity});
  refreshKeys();
}
function stop(id) {
  const note = held.get(id);
  if (note == null) return;
  held.delete(id);
  if (![...held.values()].includes(note)) send('note',{key:note,velocity:0});
  refreshKeys();
}
function expression() {
  send('expression',{bend:view.bend,wheel:view.wheel,pedal:view.pedal});
  if (refs.pedal) refs.pedal.setAttribute('aria-pressed',String(view.pedal));
}
function releaseAll() {
  held.clear();
  view.pedal = false;
  spaceDown = false;
  view.bend = 0;
  view.wheel = 0;
  if (refs.pedal) refs.pedal.setAttribute('aria-pressed','false');
  if (refs.bend) {
    stopMotion(refs.bend);
    refs.bend.value = 50;
  }
  if (refs.wheel) refs.wheel.value = 0;
  if (api && snapshot) send('release_keys');
  refreshKeys();
}
function refreshKeys() {
  const active = new Set(held.values());
  for (const [node,note] of keys) {
    const midi = Boolean(output?.midi_keys?.[note >> 5] & (1 << (note % 32)));
    const playing = String(active.has(note) || midi);
    if (node.dataset.playing !== playing) {
      const initialized = node.dataset.playing !== undefined;
      node.dataset.playing = playing;
      if (initialized) moveKey(node,playing === 'true');
    }
  }
}
function buildKeys(container) {
  container.replaceChildren();
  keys = [];
  let white = 0;
  const start = 48 + view.octave * 12;
  for (let n = 0; n < 37; n++) {
    const note = start + n;
    const black = isBlack(note);
    const caption = `${noteNames[note % 12]}${Math.floor(note / 12) - 1}`;
    const key = button(caption,note % 12 === 0 ? el('span','key-caption',caption) : '',
      event => { if (event.detail === 0) { const id=`key-${note}`; play(id,note); setTimeout(() => stop(id),140); } },
      black ? 'key black-key' : 'key white-key');
    key.dataset.note = note;
    key.style.setProperty('--key',black ? white - .31 : white);
    if (!black) white++;
    key.tabIndex = n === 0 ? 0 : -1;
    keys.push([key,note]);
    container.append(key);
  }
  container.style.setProperty('--white-count',white);
  refreshKeys();
}
function keyboard() {
  const bed = el('div','keybed');
  bed.setAttribute('aria-label',t('Keyboard'));
  const byPoint = event => document.elementFromPoint(event.clientX,event.clientY)?.closest('.key');
  const pressureGestures = new Map();
  bed.addEventListener('pointerdown', event => {
    if (event.button !== 0) return;
    const key = event.target.closest('.key');
    if (!key) return;
    event.preventDefault();
    bed.setPointerCapture(event.pointerId);
    if (event.shiftKey && event.pointerType === 'mouse') {
      pressureGestures.set(event.pointerId,{y:event.clientY,value:0,sent:0,frame:0});
    }
    play(event.pointerId,Number(key.dataset.note),event.pressure > 0 && event.pointerType !== 'mouse' ? Math.round(48 + event.pressure * 79) : 99);
  });
  bed.addEventListener('pointermove',event => {
    if (!bed.hasPointerCapture(event.pointerId)) return;
    const id = event.pointerId;
    const gesture = pressureGestures.get(id);
    if (gesture) {
      gesture.value = Math.max(0,Math.min(127,Math.round((gesture.y - event.clientY) * 127 / 72)));
      if (!gesture.frame && gesture.value !== gesture.sent) {
        gesture.frame = requestAnimationFrame(() => {
          gesture.frame = 0;
          const key = held.get(id);
          if (key == null || gesture.value === gesture.sent) return;
          gesture.sent = gesture.value;
          send('poly_pressure',{key,value:gesture.value});
        });
      }
      return;
    }
    const key = byPoint(event);
    if (!key) stop(event.pointerId); else play(event.pointerId,Number(key.dataset.note));
  });
  for (const type of ['lostpointercapture','pointerup','pointercancel']) bed.addEventListener(type,event => {
    const gesture = pressureGestures.get(event.pointerId);
    if (gesture) cancelAnimationFrame(gesture.frame);
    pressureGestures.delete(event.pointerId);
    stop(event.pointerId);
  });
  bed.addEventListener('keydown', event => {
    const index = keys.findIndex(([key]) => key === event.target);
    const step = { ArrowLeft:-1, ArrowRight:1 }[event.key];
    if (index < 0 || !step) return;
    event.preventDefault();
    const next = keys[index + step]?.[0];
    if (next) { event.target.tabIndex = -1; next.tabIndex = 0; next.focus(); }
  });
  const octave = el('output','octave-display',view.octave > 0 ? `+${view.octave}` : String(view.octave));
  const shift = delta => {
    const next = Math.max(-2,Math.min(3,view.octave + delta));
    if (next === view.octave) return;
    releaseAll();
    view.octave = next;
    octave.value = next > 0 ? `+${next}` : next;
    buildKeys(bed);
  };
  refs.pedal = button('Sustain','↘',() => { view.pedal = !view.pedal; expression(); },'icon-button');
  refs.pedal.setAttribute('aria-pressed',String(view.pedal));
  const wheel = (label, value, change, spring = false) => {
    const fader = el('alloy-fader');
    fader.dataset.axis = 'vertical';
    fader.dataset.label = 'hidden';
    fader.dataset.readout = 'hidden';
    fader.dataset.center = String(spring);
    fader.setAttribute('label',t(label));
    fader.setAttribute('value',String(value));
    fader.title = t(label);
    const sendValue = () => { change(fader.value); expression(); };
    fader.addEventListener('input',() => {
      stopMotion(fader);
      sendValue();
    });
    fader.addEventListener('pointerdown',() => {
      stopMotion(fader);
      glow(fader.face);
    });
    if (spring) {
      const release = () => {
        if (fader.value === 50) return;
        const offset = (fader.value - 50) / 100;
        fader.value = 50;
        sendValue();
        motion(fader,{ '--fader-offset': [offset, 0], duration:125 });
      };
      for (const type of ['pointerup','pointercancel','lostpointercapture','focusout']) {
        fader.addEventListener(type,release);
      }
    }
    return fader;
  };
  const wheelChannel = (fader, symbol) => {
    const icon = el('span','wheel-mark',symbol);
    icon.setAttribute('aria-hidden','true');
    return el('div','wheel-channel',fader,icon);
  };
  refs.bend = wheel('Pitch bend',50 + view.bend * 50,value => { view.bend = (value - 50) / 50; },true);
  refs.wheel = wheel('Mod wheel',view.wheel * 100,value => { view.wheel = value / 100; });
  buildKeys(bed);
  return el('section','keyboard-panel',heading('Keyboard',[
    info('Play with the mouse or the Z–M and Q–U rows. Space holds sustain. Shift-drag a key up for poly aftertouch.'),
    button('Octave down','−',() => shift(-1),'icon-button'),
    octave,button('Octave up','+',() => shift(1),'icon-button'),refs.pedal,
  ]),el('div','keyboard-body',
    el('div','wheels',wheelChannel(refs.bend,'↕'),wheelChannel(refs.wheel,'∿')),bed));
}

function render() {
  const firstRender = !root.childElementCount;
  rendering = true;
  document.documentElement.lang = snapshot.preferences.language;
  document.documentElement.dataset.theme = snapshot.preferences.theme;
  syncBindings = [];
  refs = {};
  root.replaceChildren();
  refs.editor = el('section','editor');
  refs.editor.addEventListener('wheel',keepEditorScrollInside,{passive:false});
  if (onlyPanel) {
    root.classList.add('floating-shell');
    root.append(refs.editor);
  } else {
    refs.performance = performance();
    refs.performanceLayer = view.layer;
    const left = el('aside','performance-rail',refs.performance,xyPad());
    root.append(topBar(),el('div','workbench',left,refs.editor,monitor()),keyboard());
  }
  renderEditor(false);
  rendering = false;
  root.setAttribute('aria-busy','false');
  if (firstRender && onlyPanel) {
    reveal(refs.editor,{across:-12,distance:3,duration:210,startOpacity:.58});
  } else if (firstRender) {
    reveal([...root.querySelectorAll('.top-bar,.performance-rail,.editor,.output-rail,.keyboard-panel')],
      { distance:5, duration:210, spacing:22, startOpacity:.66 });
  }
}
function modal(title, ...content) {
  const dialog = el('dialog','instrument-dialog',el('div','dialog-top',el('h2','',t(title)),
    button('Close','×',() => dialog.close(),'icon-button')),...content);
  dialog.addEventListener('close', () => dialog.remove(), {once:true});
  document.body.append(dialog);
  dialog.showModal();
  reveal(dialog,{distance:7,duration:185,startOpacity:.66});
  return dialog;
}
function saveDialog() {
  const name = el('input','text-input');
  name.type = 'text'; name.required = true; name.maxLength = 48; name.value = snapshot.selected ?? factory[snapshot.performance.preset];
  const saveButton = el('button','action-button primary',t('Save'));
  const confirmation = el('p','confirm-replace',t('Replace this sound?'));
  confirmation.hidden = true;
  const form = el('form','dialog-fields',el('label','field',el('span','field-label',t('Sound name')),name),confirmation,
    el('div','dialog-actions',button('Cancel',t('Cancel'),() => dialog.close(),'action-button'),saveButton));
  name.addEventListener('input',() => { confirmation.hidden = true; saveButton.textContent = t('Save'); });
  const dialog = modal('Save sound',form);
  form.addEventListener('submit',async event => {
    event.preventDefault();
    const clean = name.value.trim();
    if (!clean) return;
    if (snapshot.saved.includes(clean) && confirmation.hidden) {
      confirmation.hidden = false; saveButton.textContent = t('Replace'); return;
    }
    const next = await command('save',{name:clean});
    if (next) { dialog.close(); show('Saved'); }
  });
  name.focus(); name.select();
}
function settingsDialog() {
  const languages = ['en','ja','zh-CN'];
  let dialog;
  const change = async options => {
    if (await command('preferences',{options})) { dialog.close(); settingsDialog(); }
  };
  const language = selectControl('Language',['English','日本語','简体中文'],i => change({...snapshot.preferences,language:languages[i]}));
  language.value = languages.indexOf(snapshot.preferences.language);
  const themes = ['black','white'];
  const finish = selectControl('Finish',['Dark','Light'],i => change({...snapshot.preferences,theme:themes[i]}));
  finish.value = themes.indexOf(snapshot.preferences.theme);
  const midi = el('select','control-select');
  midi.setAttribute('aria-label',t('MIDI input'));
  const refreshPorts = async () => {
    const ports = await command('midi_ports');
    if (!ports) return;
    const blank = el('option','',t('None')); blank.value = '';
    midi.replaceChildren(blank);
    for (const port of ports) { const option = el('option','',port.name); option.value = port.id; midi.append(option); }
    midi.value = snapshot.midi ?? '';
    if (midi.selectedIndex === -1) midi.value = '';
  };
  midi.addEventListener('change', async () => {
    const port = midi.value ? Number(midi.value) : null;
    if (!await command('connect_midi',{port})) await refreshPorts();
  });
  dialog = modal('Settings',el('div','dialog-fields',
    el('label','field',el('span','field-label',t('Language')),language),
    el('label','field',el('span','field-label',t('Finish')),finish),
    el('div','midi-setting',el('label','field',el('span','field-label',t('MIDI input')),midi),
      button('Refresh','↻',refreshPorts,'icon-button'))));
  refreshPorts();
}

function paintOutput(report) {
  output = report;
  if (!refs.meter) return;
  paintScope(report.online ? report.scope_preview : []);
  refs.meter.setLevels(...report.peak.map(value => 20 * Math.log10(Math.max(value,0.00001))));
  const voice = `${String(report.voices).padStart(2,'0')} / 32`;
  const rate = report.online ? `${report.rate / 1000} kHz` : '— kHz';
  if (refs.voice.value !== voice) {
    refs.voice.value = voice;
    glow(refs.voice,.32);
  }
  if (refs.rate.value !== rate) refs.rate.value = rate;
  const label = t(report.online ? 'Audio online' : 'Audio offline');
  const statusLabel = `${label}. ${t('Restart audio')}`;
  const title = snapshot.audio_error ? `${label}\n${snapshot.audio_error}` : `${label} · ${t('Restart audio')}`;
  if (refs.status.dataset.online !== String(report.online)) {
    refs.status.dataset.online = String(report.online);
    glow(refs.status,.45);
  }
  if (refs.status.getAttribute('aria-label') !== statusLabel) refs.status.setAttribute('aria-label',statusLabel);
  if (refs.status.title !== title) refs.status.title = title;
  if (refs.point && !padHeld) movePad(refs.point,...report.pad);
  refreshKeys();
}
function registerKeys() {
  const editing = event => Boolean(event.target instanceof Element &&
    event.target.closest('input,select,textarea,[contenteditable],dialog,.xy-pad'));
  window.addEventListener('keydown', event => {
    if (event.repeat || event.metaKey || event.ctrlKey || event.altKey || editing(event) || document.querySelector('dialog[open]')) return;
    if (event.code === 'Space' && !(event.target instanceof HTMLButtonElement)) {
      event.preventDefault(); spaceDown = true; view.pedal = true; expression();
    } else if (Object.hasOwn(qwerty,event.code)) {
      event.preventDefault(); play(event.code,48 + view.octave * 12 + qwerty[event.code]);
    }
  });
  window.addEventListener('keyup', event => {
    if (Object.hasOwn(qwerty,event.code)) stop(event.code);
    if (event.code === 'Space' && spaceDown) {
      spaceDown = false; view.pedal = false; expression();
    }
  });
  window.addEventListener('blur',releaseAll);
}
async function boot() {
  if (!api) { root.append(el('p','loading',t('Opening instrument…'))); return; }
  root.addEventListener('click',event => {
    const control = event.target.closest('button:not(.key)');
    if (control?.isConnected) glow(control);
  });
  await api.event.listen('document-changed', event => apply(event.payload));
  await api.event.listen('renderer-error', event => failed(event.payload));
  if (onlyPanel) {
    await appWindow.onCloseRequested(event => {
      event.preventDefault();
      return transferPanel(onlyPanel,false);
    });
  }
  apply(await invoke('snapshot'));
  if (!onlyPanel) {
    registerKeys();
    const sample = async () => {
      try { if (!document.hidden) paintOutput(await invoke('report')); }
      catch (error) { console.warn(String(error)); }
      setTimeout(sample,45);
    };
    sample();
  }
}
boot().catch(error => { root.append(el('p','loading',t('Could not complete the operation.'))); failed(error); });
