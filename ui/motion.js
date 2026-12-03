import { animate, stagger, utils } from './vendor/anime-5.0.0.min.mjs';

const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');
const active = new Map();
const padTargets = new WeakMap();

export function stopMotion(target) {
  const run = active.get(target);
  if (!run) return;
  active.delete(target);
  run.animation.cancel();
  if (!run.persist) utils.cleanInlineStyles(run.animation);
  run.cancelled?.();
}

reducedMotion.addEventListener('change', event => {
  if (!event.matches) return;
  for (const [target, run] of active) {
    stopMotion(target);
    run.settle?.();
  }
});

export function motion(target, properties, { persist = false, settle, cancelled } = {}) {
  stopMotion(target);
  if (reducedMotion.matches) {
    settle?.();
    return;
  }
  const animation = animate(target, {
    ease: 'out(3)',
    ...properties,
    onComplete(instance) {
      active.delete(target);
      if (!persist) utils.cleanInlineStyles(instance);
      settle?.();
    },
  });
  active.set(target, { animation, persist, settle, cancelled });
}

export function reveal(target, { distance = 4, across = 0, duration = 155, spacing = 0, startOpacity = .78 } = {}) {
  if (!target || (Array.isArray(target) && !target.length)) return;
  motion(target, {
    opacity: [startOpacity, 1],
    translateY: [distance, 0],
    ...(across ? {translateX: [across, 0]} : {}),
    delay: spacing ? stagger(spacing) : 0,
    duration,
  });
}

export function glow(target, amount = .25) {
  if (target) motion(target, { filter: [`brightness(${1 + amount})`, 'brightness(1)'], duration: 180 });
}

export function departPanel(target, distance) {
  return new Promise(resolve => {
    const finish = () => { clearTimeout(timeout); resolve(); };
    // Complete the native operation even if an occluded WebView stops producing frames.
    const timeout = setTimeout(finish, 180);
    motion(target, {opacity:[1,.45], translateX:[0,distance], duration:105},
      {persist:true, settle:finish, cancelled:finish});
  });
}

export function resetPanelMotion(target) {
  stopMotion(target);
  target.style.removeProperty('transform');
  target.style.removeProperty('opacity');
}

export function moveKey(key, down) {
  const previous = parseFloat(key.style.getPropertyValue('--key-travel'));
  const from = Number.isFinite(previous) ? previous : Number(!down);
  motion(key, { '--key-travel': [from, Number(down)], duration: down ? 60 : 125 }, {
    persist: true,
    settle: () => key.style.removeProperty('--key-travel'),
  });
}

export function movePad(point, x, y, immediate = false) {
  const previous = padTargets.get(point);
  if (!immediate && previous?.[0] === x && previous[1] === y) return;
  padTargets.set(point, [x, y]);
  const settle = () => {
    point.style.setProperty('--x', x);
    point.style.setProperty('--y', y);
  };
  if (immediate) {
    stopMotion(point);
    settle();
    return;
  }
  motion(point, { '--x': x, '--y': y, duration: 50, ease: 'linear' }, { persist: true, settle });
}
