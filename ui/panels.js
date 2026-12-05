export const tabs = { osc: 'Oscillators', filter: 'Filters', mod: 'Modulation', motion: 'Motion', effects: 'Effects' };
export const waves = ['Saw', 'Pulse', 'Triangle', 'Sine', 'Wavetable', 'Wavefold', 'Saw + pulse'];
// Keep the stored model IDs while displaying the two ladder slopes together.
const models = ['Ladder LP 24 dB/oct', 'State LP', 'State HP', 'State BP', 'Bypass', 'Ladder LP 12 dB/oct'];
const modelOrder = [0, 5, 1, 2, 3, 4];
const lfoWaves = ['Sine', 'Triangle', 'Pulse', 'Sample/hold'];
const envelopes = ['Amp envelope', 'Filter envelope', 'EG 3', 'EG 4'];
const lfos = ['LFO 1', 'LFO 2', 'LFO 3', 'LFO 4', 'LFO 5'];
const sources = ['Off', ...lfos, ...envelopes, 'Velocity', 'Note', 'X', 'Y', 'Mod wheel', 'Random', 'Poly Aftertouch', 'Channel Aftertouch'];
const targets = ['Pitch', 'Filter A', 'Filter B', 'Shape', 'Level', 'Pan', 'Resonance', 'A/B'];
const laneNames = ['Timing', 'Pitch', 'Cutoff', 'Shape'];

export function renderPanel(kind, context, content, state) {
  const { el, t, layer: n, knob, select, toggle, localSelect } = context;
  const prefix = `layers.${n}`;
  const group = (...children) => el('div', 'knob-row', ...children);
  const knobs = (path, specs) => specs.map(([name, label]) => knob(`${path}.${name}`, label));
  const section = (label, ...children) => el('section', 'module', el('h3', 'module-label', t(label)), ...children);
  const filterModel = (label, path) => el('div', 'side-module',
    el('h3', 'module-label', t(label)), select(path, 'Model', models, 0, modelOrder));

  if (kind === 'osc') {
    const rows = Array.from({ length: 4 }, (_, i) => {
      const path = `${prefix}.oscillators.${i}`;
      return el('div', 'oscillator-row',
        el('div', 'oscillator-identity',
          el('div', 'oscillator-name', el('span', 'channel-number', `0${i + 1}`), `OSC ${i + 1}`),
          select(path + '.wave', 'Waveform', waves)),
        group(...knobs(path, [['level','Level'], ['tune','Tune'], ['fine','Fine'], ['shape','Shape'], ['balance','A/B']])),
        el('div', 'oscillator-switches', toggle(path + '.on','On'), toggle(path + '.sync','Sync')));
    });
    content.append(el('div', 'oscillator-bank', ...rows), el('div', 'oscillator-footer',
      section('Mixer', group(...knobs(prefix, [['noise','Noise'], ['ring','Ring'], ['xmod','X-Mod']]))),
      section('Voice card', group(...knobs(prefix, [['drift','Drift'], ['glide','Glide'], ['pan','Pan']])))));
  }
  if (kind === 'filter') {
    for (let i = 0; i < 2; i++) {
      const path = `${prefix}.filters.${i}`;
      content.append(el('div','filter-row', filterModel(i === 0 ? 'Filter A' : 'Filter B', path + '.kind'),
        group(...knobs(path, [['cutoff','Cutoff'], ['resonance','Resonance'], ['env','Envelope'], ['keytrack','Key track']]))));
    }
    content.append(el('div','oscillator-footer',
      section('Routing', select(prefix + '.series','Routing',['Parallel','Series'])),
      section('VCA', select(prefix + '.vca','VCA',['Linear','Vintage','Square law']))));
  }
  if (kind === 'mod') {
    const ep = `${prefix}.envelopes.${state.envelope}`;
    const lp = `${prefix}.lfos.${state.lfo}`;
    content.append(section('Envelope',
      el('div','module-selectors', localSelect('Envelope', envelopes, state.envelope, index => { state.envelope = index; }),
        select(ep + '.curve','Curve',['Soft','Linear','Snap']), toggle(ep + '.looping','Loop')),
      group(...knobs(ep, [['delay','Delay'], ['attack','Attack'], ['hold','Hold'], ['decay','Decay'], ['sustain','Sustain'], ['release','Release']]))),
      section('LFO', el('div','lfo-row',el('div','module-selectors',
        localSelect('LFO',lfos,state.lfo,index => { state.lfo = index; }), select(lp + '.wave','Waveform',lfoWaves)),
        group(...knobs(lp,[['rate','Rate'],['depth','Depth']])))));
    const routes = Array.from({ length: 6 }, (_, i) => {
      const path = `${prefix}.routes.${i}`;
      return el('div','route',el('span','route-index',String(i + 1)),select(path + '.source','Source',sources),
        select(path + '.target','Target',targets),knob(path + '.amount','Amount'));
    });
    content.append(section('Matrix',el('div','matrix',...routes)));
  }
  if (kind === 'motion') {
    content.append(el('div','motion-toolbar',toggle(prefix + '.motion','On'), knob('bpm','Tempo')));
    laneNames.forEach((name, i) => {
      const path = `${prefix}.lanes.${i}`;
      const values = Array.from({ length: 8 }, (_, step) => context.step(path + '.' + step, `${t(name)} · ${t('Step')} ${step + 1}`));
      content.append(el('section','lane',
        el('div','lane-caption',el('h3','module-label',t(name)),select(path + '.length','Loop length',
          Array.from({ length: 8 }, (_, index) => String(index + 1)),1)),
        el('div','steps',...values)));
    });
  }
  if (kind === 'effects') {
    content.append(section('Layer inserts', group(...knobs(prefix, [['drive','Drive'], ['chorus','Chorus'], ['delay','Delay']]))),
      section('Master', group(knob('reverb','Reverb'), knob('tone','Tone'), knob('volume','Volume'))));
  }
}
