/**
 * The mail that falls onto the window. What nobody waits for piles up on its
 * edge; what needs somebody goes through, into the app.
 */
import { still } from './motion';

const FALL = 'cubic-bezier(0.55, 0.06, 0.9, 0.55)';

/** The same pile on every visit. */
function numbers(seed: number): () => number {
  return () => {
    seed = (seed * 16807) % 2147483647;
    return seed / 2147483647;
  };
}

export function pile(): void {
  const box = document.querySelector<HTMLElement>('.pile');
  if (!box) return;
  const slips = [...box.querySelectorAll<HTMLElement>('.slip:not(.slip-needs)')].filter(
    (s) => getComputedStyle(s).display !== 'none',
  );
  const needs = [...box.querySelectorAll<HTMLElement>('.slip-needs')].filter(
    (s) => getComputedStyle(s).display !== 'none',
  );
  const { width, height } = box.getBoundingClientRect();
  const from = -box.getBoundingClientRect().top - scrollY - 40;
  const next = numbers(20);

  // How high the pile is at each place, in steps of 8 pixels.
  const top = new Array<number>(Math.ceil(width / 8)).fill(0);
  const rest = slips.flatMap((slip) => {
    const wide = slip.offsetWidth;
    // The lowest of a few places, as if it slid down there.
    let best = { x: 0, at: Infinity };
    for (let i = 0; i < 60; i++) {
      const x = next() * Math.max(0, width - wide);
      const under = top.slice(Math.floor(x / 8), Math.ceil((x + wide) / 8));
      const at = Math.max(...under);
      // Among places that are as good, the first: that keeps it uneven.
      if (at < best.at - 3) best = { x, at };
    }
    const lean = best.at ? (next() - 0.5) * 7 : (next() - 0.5) * 1.2;
    const lift = Math.abs(Math.sin((lean * Math.PI) / 180)) * wide * 0.5;
    const high = slip.offsetHeight + lift + 1;
    // Never over the words above it.
    if (best.at + high > height) return [];
    for (let i = Math.floor(best.x / 8); i < Math.ceil((best.x + wide) / 8); i++) top[i] = best.at + high;
    return [{ slip, x: best.x, y: height - best.at - slip.offsetHeight - lift, lean }];
  });

  const place = (x: number, y: number, lean: number) => `translate(${x}px, ${y}px) rotate(${lean}deg)`;
  for (const r of rest) {
    r.slip.style.visibility = 'visible';
    r.slip.style.transform = place(r.x, r.y, r.lean);
  }
  if (still) return;

  let after = 250;
  rest.forEach((r, i) => {
    const drop = r.y - from;
    const time = 380 + Math.sqrt(drop) * 11;
    r.slip.animate(
      [
        { transform: place(r.x, from, r.lean * 4 - 6), easing: FALL },
        { transform: place(r.x, r.y, r.lean * 1.5), offset: 0.8, easing: 'cubic-bezier(0.2, 0.7, 0.4, 1)' },
        { transform: place(r.x, r.y - 3, r.lean * 0.7), offset: 0.88, easing: 'ease-in' },
        { transform: place(r.x, r.y, r.lean) },
      ],
      { duration: time, delay: after, fill: 'backwards' },
    );
    after += 62 + next() * 40;
    // In between, one that needs somebody falls through the edge.
    const special = needs[Math.floor((i / rest.length) * needs.length)];
    if (special && !special.dataset.gone && i % Math.max(1, Math.floor(rest.length / needs.length)) === 1) {
      special.dataset.gone = 'true';
      const x = next() * (width - special.offsetWidth);
      special.style.visibility = 'visible';
      special.style.transform = place(x, height + 60, 0);
      special.animate(
        [{ transform: place(x, from, -5), easing: FALL }, { transform: place(x, height + 60, 2) }],
        { duration: time + 260, delay: after + 120, fill: 'backwards' },
      ).onfinish = () => special.remove();
    }
  });

  // One that is taken flies off, and what lay on it settles.
  for (const r of rest) {
    r.slip.addEventListener('pointerdown', (e) => {
      const away = e.offsetX < r.slip.offsetWidth / 2 ? 1 : -1;
      r.slip.animate(
        [
          { transform: place(r.x, r.y, r.lean) },
          { transform: place(r.x + away * 180, r.y - 170, r.lean + away * 28), opacity: 0 },
        ],
        { duration: 520, easing: 'cubic-bezier(0.23, 1, 0.32, 1)', fill: 'forwards' },
      ).onfinish = () => r.slip.remove();
      for (const o of rest) {
        const above =
          o !== r && o.y < r.y && o.x < r.x + r.slip.offsetWidth && o.x + o.slip.offsetWidth > r.x;
        if (!above || !o.slip.isConnected) continue;
        const under = rest.filter(
          (u) =>
            u !== o &&
            u !== r &&
            u.slip.isConnected &&
            u.y > o.y &&
            u.x < o.x + o.slip.offsetWidth &&
            u.x + u.slip.offsetWidth > o.x,
        );
        const floor = Math.min(height, ...under.map((u) => u.y)) - o.slip.offsetHeight - 1;
        if (floor - o.y < 6) continue;
        const was = place(o.x, o.y, o.lean);
        o.y = floor;
        o.slip.style.transform = place(o.x, o.y, o.lean);
        o.slip.animate([{ transform: was }, { transform: o.slip.style.transform }], {
          duration: 260,
          easing: FALL,
        });
      }
      r.y = height + 999;
    });
  }
}
