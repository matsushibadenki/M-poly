import { glow, motion, stopMotion } from './motion.js';

let nextControlId = 0;

class AlloyControl extends HTMLElement {
  connectedCallback() {
    if (this.input) return;
    this.input = document.createElement('input');
    this.input.type = 'range';
    this.input.min = 0;
    this.input.max = 100;
    this.input.value = this.getAttribute('value') ?? 50;
    this.input.id = `alloy-${++nextControlId}`;

    this.caption = document.createElement('label');
    this.caption.htmlFor = this.input.id;
    this.label = this.getAttribute('label') ?? '';
    this.output = document.createElement('output');
    this.output.htmlFor = this.input.id;
    this.face = document.createElement('div');
    this.face.className = 'face';
    this.append(this.caption, this.face, this.output);
    this.face.append(this.input);
    this.input.addEventListener('input', () => this.paint());
    this.paint();
  }

  enableNumberInput() {
    const number = document.createElement('input');
    number.type = 'number';
    number.className = 'control-value';
    const display = this.displayRange;
    number.min = display?.min ?? this.input.min;
    number.max = display?.max ?? this.input.max;
    number.step = display?.step ?? '1';
    number.setAttribute('aria-labelledby', this.caption.id = `${this.input.id}-label`);
    this.output.replaceWith(number);
    this.number = number;
    const commit = () => {
      const entered = number.valueAsNumber;
      if (Number.isFinite(entered)) {
        const bounded = Math.min(Number(number.max), Math.max(Number(number.min), entered));
        const value = Math.round(display ? display.decode(bounded) : bounded);
        if (value !== this.value) {
          this.value = value;
          this.input.dispatchEvent(new Event('input', { bubbles: true }));
        }
      }
      this.paint();
    };
    number.addEventListener('change', commit);
    number.addEventListener('keydown', event => {
      if (event.key === 'Escape') this.paint();
      else if (event.key === 'Enter') commit();
      else return;
      event.preventDefault();
      number.blur();
    });
    this.paint();
  }

  set label(value) {
    this.caption.textContent = value;
  }

  set value(value) {
    this.input.value = value;
    this.paint();
  }

  get value() {
    return this.input.valueAsNumber;
  }

  paint() {
    this.style.setProperty('--level', this.value / 100);
    if (this.number) {
      const displayed = this.displayRange?.encode(this.value) ?? this.value;
      if (this.displayRange && this.input.getAttribute('aria-valuetext') !== String(displayed)) {
        this.input.setAttribute('aria-valuetext', String(displayed));
      }
      if (this.number.valueAsNumber !== displayed) this.number.value = String(displayed);
    } else {
      this.output.value = String(this.value).padStart(2, '0');
    }
  }
}

class AlloyProgress extends AlloyControl {
  connectedCallback() {
    if (this.input) return;
    super.connectedCallback();
    this.input.addEventListener('input', () => cancelAnimationFrame(this.animation));
    this.input.addEventListener('pointerdown', () => cancelAnimationFrame(this.animation));
    this.input.addEventListener('keydown', event => {
      if (event.key === 'Home' || event.key === 'End') cancelAnimationFrame(this.animation);
      const increments = { ArrowLeft: -2, ArrowDown: -2, ArrowRight: 2, ArrowUp: 2, PageDown: -10, PageUp: 10 };
      if (!Object.hasOwn(increments, event.key) || event.altKey || event.metaKey || event.ctrlKey) return;
      event.preventDefault();
      cancelAnimationFrame(this.animation);
      this.value += increments[event.key] * (event.shiftKey ? 5 : 1);
      this.input.dispatchEvent(new Event('input', { bubbles: true }));
    });
  }

  disconnectedCallback() {
    cancelAnimationFrame(this.animation);
  }

  paint() {
    super.paint();
    this.output.value = `${this.value}%`;
  }

  animateTo(target, duration) {
    cancelAnimationFrame(this.animation);
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) {
      this.value = target;
      return;
    }
    const initial = this.value;
    const start = performance.now();
    const frame = now => {
      const time = Math.min(1, (now - start) / duration);
      this.value = Math.round(initial + (target - initial) * (1 - (1 - time) ** 3));
      if (time < 1) this.animation = requestAnimationFrame(frame);
    };
    this.animation = requestAnimationFrame(frame);
  }
}

customElements.define('alloy-progress', AlloyProgress);

class AlloyKnob extends AlloyControl {
  connectedCallback() {
    if (this.input) return;
    super.connectedCallback();
    this.enableNumberInput();
    const ticks = document.createElement('div');
    ticks.className = 'ticks';
    ticks.setAttribute('aria-hidden', 'true');
    this.ticks = [];
    for (let index = 0; index <= 20; index++) {
      const tick = document.createElement('i');
      tick.style.setProperty('--angle', `${-135 + index * 13.5}deg`);
      ticks.append(tick);
      this.ticks.push(tick);
    }
    const dial = document.createElement('span');
    dial.className = 'dial';
    this.face.prepend(ticks, dial);
    this.paint();

    this.input.addEventListener('input', () => stopMotion(this.face));
    let drag;
    this.input.addEventListener('pointerdown', event => {
      if (!event.isPrimary || event.button !== 0) return;
      event.preventDefault();
      stopMotion(this.face);
      glow(dial);
      this.input.focus();
      this.input.setPointerCapture(event.pointerId);
      drag = { id: event.pointerId, y: event.clientY, value: this.value };
    });
    this.input.addEventListener('pointermove', event => {
      if (drag?.id !== event.pointerId) return;
      const value = Math.min(100, Math.max(0, Math.round(drag.value + (drag.y - event.clientY) * (event.shiftKey ? .2 : .7))));
      if (value === this.value) return;
      this.value = value;
      this.input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    this.input.addEventListener('lostpointercapture', () => { drag = undefined; });
  }

  paint() {
    super.paint();
    this.ticks?.forEach((tick, index) => {
      tick.classList.toggle('lit', this.value > 0 && index * 5 <= this.value);
    });
  }
}

class AlloyFader extends AlloyControl {
  connectedCallback() {
    if (this.input) return;
    super.connectedCallback();
    if (this.dataset.axis === 'vertical') this.input.setAttribute('aria-orientation','vertical');

    this.enableNumberInput();
    const thumb = document.createElement('span');
    thumb.className = 'fader-thumb';
    thumb.setAttribute('aria-hidden', 'true');
    this.face.append(thumb);

    let drag;
    thumb.addEventListener('pointerdown', event => {
      if (!event.isPrimary || event.button !== 0 || drag) return;
      event.preventDefault();
      this.input.focus();
      thumb.setPointerCapture(event.pointerId);
      const vertical = this.dataset.axis === 'vertical';
      const track = this.face.getBoundingClientRect();
      const grip = thumb.getBoundingClientRect();
      drag = {
        id: event.pointerId,
        vertical,
        position: vertical ? -event.clientY : event.clientX,
        travel: Math.max(1, vertical ? track.height - grip.height : track.width - grip.width),
        value: this.value,
      };
    });
    thumb.addEventListener('pointermove', event => {
      if (event.pointerId !== drag?.id) return;
      const position = drag.vertical ? -event.clientY : event.clientX;
      const value = Math.max(0, Math.min(100, Math.round(drag.value + (position - drag.position) / drag.travel * 100)));
      if (this.value === value) return;
      this.value = value;
      this.input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    for (const type of ['pointerup', 'pointercancel', 'lostpointercapture']) {
      thumb.addEventListener(type, event => {
        if (event.pointerId === drag?.id) drag = undefined;
      });
    }
  }
}

class AlloySwitch extends HTMLElement {
  connectedCallback() {
    if (this.button) return;
    this.caption = document.createElement('span');
    this.caption.id = `alloy-${++nextControlId}`;
    this.label = this.getAttribute('label') ?? '';
    this.button = document.createElement('button');
    this.button.type = 'button';
    this.button.setAttribute('role', 'switch');
    this.button.setAttribute('aria-labelledby', this.caption.id);
    this.button.className = 'rocker';
    this.button.append(document.createElement('span'));
    this.append(this.caption, this.button);
    this.value = this.getAttribute('value') === 'true';
    this.button.addEventListener('click', () => {
      this.value = !this.value;
      this.dispatchEvent(new Event('input', { bubbles: true }));
    });
  }

  set label(value) {
    this.caption.textContent = value;
  }

  set value(value) {
    const before = this.button.getAttribute('aria-checked');
    const checked = String(value);
    if (before === checked) return;
    this.button.setAttribute('aria-checked', checked);
    if (before === null || !this.closest('[data-variant="simple"]')) return;
    const grip = this.button.firstElementChild;
    const offset = parseFloat(grip.style.getPropertyValue('--switch-offset')) || 0;
    const from = offset + (value ? -100 : 100);
    motion(grip,{ '--switch-offset': [`${from}%`, '0%'], duration:140 });
  }

  get value() {
    return this.button.getAttribute('aria-checked') === 'true';
  }
}

class AlloyPushButton extends HTMLElement {
  connectedCallback() {
    if (this.button) return;
    this.button = document.createElement('button');
    this.button.type = 'button';
    this.label = this.getAttribute('label') ?? 'Push';
    if (this.hasAttribute('toggle')) {
      this.pressed = false;
      this.button.addEventListener('click', () => { this.pressed = !this.pressed; });
    }
    this.append(this.button);
  }

  get pressed() {
    return this.button?.getAttribute('aria-pressed') === 'true';
  }

  set pressed(value) {
    if (!this.button || !this.hasAttribute('toggle')) return;
    const changed = this.pressed !== Boolean(value);
    this.button.setAttribute('aria-pressed', String(Boolean(value)));
    if (changed) this.dispatchEvent(new CustomEvent('buttonchange', {
      bubbles: true,
      detail: { pressed: this.pressed },
    }));
  }

  set label(value) {
    if (this.dataset.shape) {
      this.button.setAttribute('aria-label', value);
      this.button.title = value;
    } else {
      this.button.textContent = value;
    }
  }
}

customElements.define('alloy-push-button', AlloyPushButton);
customElements.define('alloy-knob', AlloyKnob);
customElements.define('alloy-fader', AlloyFader);
customElements.define('alloy-switch', AlloySwitch);

const meterSteps = [0, -1, -2, -3, -4, -6, -9, -12, -15, -18, -24, -30, -36, -48, -60];

class AlloyLevelMeter extends HTMLElement {
  connectedCallback() {
    if (this.channels) return;
    const scale = document.createElement('div');
    scale.className = 'meter-scale';
    scale.setAttribute('aria-hidden', 'true');
    for (const step of meterSteps) {
      const tick = document.createElement('span');
      tick.textContent = step;
      scale.append(tick);
    }
    scale.append('dBFS');

    this.channels = ['L', 'R'].map(label => {
      const column = document.createElement('div');
      column.className = 'meter-channel';
      column.setAttribute('role', 'meter');
      column.setAttribute('aria-label', label);
      column.setAttribute('aria-valuemin', '-60');
      column.setAttribute('aria-valuemax', '0');
      const cells = meterSteps.map(step => {
        const cell = document.createElement('span');
        cell.className = 'meter-cell';
        cell.dataset.zone = step >= -1 ? 'peak' : step >= -6 ? 'warning' : 'signal';
        column.append(cell);
        return cell;
      });
      column.append(label);
      return { column, cells };
    });
    this.append(this.channels[0].column, scale, this.channels[1].column);
    this.setLevels(Number(this.getAttribute('left') ?? -Infinity), Number(this.getAttribute('right') ?? -Infinity));
  }

  setLevels(left, right) {
    if (!this.channels) {
      this.setAttribute('left', left);
      this.setAttribute('right', right);
      return;
    }
    this.channels.forEach(({ column, cells }, index) => {
      const input = index === 0 ? left : right;
      const level = Number.isFinite(input) ? Math.min(0, Math.round(input)) : -Infinity;
      if (column.dataset.level === String(level)) return;
      column.dataset.level = String(level);
      column.setAttribute('aria-valuenow', String(Math.max(-60, level)));
      column.setAttribute('aria-valuetext', level < -60 ? '< −60 dBFS' : `${level} dBFS`);
      cells.forEach((cell, row) => cell.classList.toggle('lit', level >= meterSteps[row]));
    });
  }
}

customElements.define('alloy-level-meter', AlloyLevelMeter);
