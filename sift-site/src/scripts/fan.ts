/**
 * One picture of the app, cut into slices that each have another theme. The
 * slice under the pointer opens, like a hand of cards, and the rest makes room.
 */
import { Spring, still, whenSeen, whileSeen } from './motion';

export function fan(pick: (name: string, dark: boolean, at?: MouseEvent) => void): {
  show: (name: string, dark: boolean) => void;
} {
  const box = document.querySelector<HTMLElement>('.fan')!;
  const says = document.querySelector<HTMLElement>('.fan-name')!;
  const names = [...document.querySelectorAll<HTMLButtonElement>('[data-theme-name]')];
  const slices = [...box.querySelectorAll<HTMLImageElement>('img')];
  const n = slices.length;
  // Closed at first: Sift's own colors, and the others wait at the side.
  const cuts = Array.from({ length: n - 1 }, () => new Spring(1.08, 1.08, 90, 17));
  let pointer: number | null = null;
  /** -1: colors of the visitor's own. */
  let chosen = 0;
  let held = false;
  let open = false;
  let seen = false;
  let running = false;
  let last = 0;
  let clock = 0;
  let rest = 9000;
  let shown = -1;

  /** How wide each slice wants to be. */
  const aim = () => {
    const at = pointer ?? 0.5 + Math.sin(clock / 2600) * 0.46;
    const weights = slices.map((_, i) => {
      if (held) return i === chosen ? 60 : 0.35;
      const away = ((i + 0.5) / n - at) * n;
      return 1 + (pointer === null ? 1.6 : 5) * Math.exp(-(away * away) / 1.1);
    });
    const all = weights.reduce((a, b) => a + b, 0);
    let sum = 0;
    cuts.forEach((c, i) => {
      sum += weights[i];
      c.to = sum / all;
    });
    return Math.max(0, Math.min(n - 1, held ? chosen : Math.floor(at * n)));
  };
  /** The pointer is over what is drawn there, not over an equal share. */
  const under = (x: number) => {
    const i = cuts.findIndex((c) => x < c.x);
    return i < 0 ? n - 1 : i;
  };

  function draw(): void {
    const lean = Math.min(70, box.clientWidth * 0.06);
    const width = box.clientWidth + lean;
    // A cut is measured on the picture, which can begin outside of the frame.
    const from = -slices[0].offsetLeft;
    const edge = (i: number) => from + (i < 0 ? -lean : i >= n - 1 ? width + lean : cuts[i].x * width);
    slices.forEach((s, i) => {
      const [a, b] = [edge(i - 1), edge(i)];
      // A hair of overlap, so that nothing shines through between two.
      s.style.clipPath = `polygon(${a}px 0, ${b + 0.6}px 0, ${b - lean + 0.6}px 100%, ${a - lean}px 100%)`;
    });
  }
  function name(i: number): void {
    if (i === shown) return;
    shown = i;
    const words = i < 0 ? 'Yours' : names[i].dataset.themeName!;
    says.replaceChildren(Object.assign(document.createElement('span'), { textContent: words }));
    names.forEach((b, k) => b.toggleAttribute('data-near', k === i));
  }
  function frame(now: number): void {
    const dt = Math.min(0.032, (now - last) / 1000);
    last = now;
    if (pointer === null && !held) clock += dt * 1000;
    const at = aim();
    let moving = false;
    for (const c of cuts) if (c.step(dt)) moving = true;
    draw();
    name(held ? chosen : pointer !== null ? under(pointer) : chosen < 0 ? -1 : at);
    // It plays for a while and then rests: a page that never does eats batteries.
    running = seen && (moving || (pointer === null && !held && clock < rest));
    if (running) requestAnimationFrame(frame);
  }
  const wake = () => {
    if (running || !seen || !open) return;
    if (still) {
      aim();
      cuts.forEach((c) => (c.x = c.to));
      draw();
      return;
    }
    running = true;
    last = performance.now();
    requestAnimationFrame(frame);
  };

  // Light next to dark, so that they stand out. The one in use looks like the page.
  const isDark = (i: number) => (i === chosen ? dark : slices[i].dataset.mode === 'dark');
  const load = () =>
    slices.forEach((s, i) => {
      const src = `/theme-${s.dataset.slug}-${isDark(i) ? 'dark' : 'light'}.webp`;
      if (s.getAttribute('src') !== src) s.src = src;
    });
  let dark = false;
  let near = false;
  // A screen ahead, so that all of them are there when it opens.
  whenSeen(
    box,
    () => {
      near = true;
      load();
    },
    '900px 0px 900px 0px',
  );
  whenSeen(box, () => {
    open = true;
    wake();
  });
  whileSeen(box, (on) => {
    seen = on;
    wake();
  });
  addEventListener('resize', draw);
  draw();

  const where = (e: PointerEvent | MouseEvent) => {
    const r = box.getBoundingClientRect();
    // Along the lean of the cuts.
    const lean = Math.min(70, r.width * 0.06);
    return Math.max(
      0,
      Math.min(0.999, (e.clientX - r.left + ((e.clientY - r.top) / r.height) * lean) / (r.width + lean)),
    );
  };
  box.addEventListener('pointermove', (e) => {
    pointer = where(e);
    // Whoever chose one sees all of it until they go on.
    if (held && Math.abs(e.movementX) > 2) held = false;
    wake();
  });
  box.addEventListener('pointerleave', () => {
    pointer = null;
    rest = clock + 5000;
    wake();
  });
  const take = (i: number, e: MouseEvent) =>
    pick(names[i].dataset.themeName!, i === chosen ? dark : slices[i].dataset.mode === 'dark', e);
  box.addEventListener('click', (e) => take(under(where(e)), e));
  names.forEach((b, i) => {
    b.addEventListener('click', (e) => take(i, e));
    const peek = () => {
      pointer = (i + 0.5) / n;
      held = false;
      wake();
    };
    b.addEventListener('pointerenter', peek);
    b.addEventListener('focus', peek);
    b.addEventListener('pointerleave', () => {
      pointer = null;
      wake();
    });
  });

  return {
    show(which, now) {
      const i = names.findIndex((b) => b.dataset.themeName === which);
      names.forEach((b, k) => b.setAttribute('aria-pressed', String(k === i)));
      if (i !== chosen) {
        chosen = i;
        held = open && i >= 0;
      }
      dark = now;
      if (near) load();
      wake();
    },
  };
}
