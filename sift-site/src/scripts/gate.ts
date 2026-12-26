/** Mail runs past a tab. What fits its description drops in and says why. */
import { still, whileSeen } from './motion';

interface Mail {
  from: string;
  subject: string;
  /** By the number of the description it fits. */
  why: Record<number, string>;
}

/** From the side to the tab. */
const HALF = 2700;

export function gate(): void {
  const box = document.querySelector<HTMLElement>('.gate')!;
  const lane = box.querySelector<HTMLElement>('.lane')!;
  const tray = box.querySelector<HTMLElement>('.tray ol')!;
  const count = box.querySelector<HTMLElement>('.tray small')!;
  const title = box.querySelector<HTMLElement>('.tray b')!;
  const tabs = [...box.querySelectorAll<HTMLButtonElement>('[data-tab]')];
  const mail = JSON.parse(box.dataset.mail!) as Mail[];
  let chosen = 0;
  let queue: Mail[] = [];
  let next = 0;
  let found = 0;
  let seen = false;
  let timer = 0;

  const keep = (m: Mail) => {
    const li = document.createElement('li');
    const from = Object.assign(document.createElement('b'), { textContent: m.from });
    li.append(
      from,
      ` ${m.subject}`,
      Object.assign(document.createElement('small'), { textContent: m.why[chosen] }),
    );
    tray.prepend(li);
    count.textContent = String(++found);
    while (tray.children.length > 3) tray.lastElementChild!.remove();
  };
  const choose = (i: number) => {
    chosen = i;
    found = 0;
    tray.replaceChildren();
    count.textContent = '0';
    title.textContent = tabs[i].dataset.tab!;
    tabs.forEach((t, k) => t.setAttribute('aria-pressed', String(k === i)));
    lane.replaceChildren();
    // One that fits after every two that don't.
    const fits = mail.filter((m) => i in m.why);
    const others = mail.filter((m) => !(i in m.why));
    queue = others.flatMap((m, k) => (k % 2 ? [m, fits[((k - 1) / 2) % fits.length]] : [m]));
    next = 0;
  };
  /** Mail is on its way already when somebody looks. */
  const start = () => {
    for (const share of [1.75, 1.42, 1.09, 0.76, 0.43, 0.1]) send(share);
  };

  /** `share`: how far it has come, 1 being the tab. */
  function send(share = 0): void {
    const m = queue[next++ % queue.length];
    const slip = document.createElement('span');
    slip.className = 'slip';
    slip.append(Object.assign(document.createElement('b'), { textContent: m.from }), m.subject);
    lane.append(slip);
    const wide = lane.clientWidth;
    const own = slip.offsetWidth;
    const mid = (wide - own) / 2;
    const fits = chosen in m.why;
    const y = (next % 3) * 6 - 6;
    const tilt = ((next % 5) - 2) * 0.8;
    const at = (x: number, down = 0, turn = tilt, size = 1) =>
      `translate(${x}px, ${y + down}px) rotate(${turn}deg) scale(${size})`;
    const to = slip.animate([{ transform: at(-own - 20) }, { transform: at(mid) }], {
      duration: HALF,
      easing: 'linear',
      fill: 'forwards',
    });
    to.currentTime = Math.min(share, 0.999) * HALF;
    to.onfinish = () => {
      if (!slip.isConnected) return;
      if (fits) {
        slip.dataset.fits = '';
        slip.animate([{ transform: at(mid) }, { transform: at(mid, 92, 0, 0.96), opacity: 0 }], {
          duration: 380,
          easing: 'cubic-bezier(0.5, 0, 0.75, 0)',
          fill: 'forwards',
        }).onfinish = () => {
          if (slip.isConnected) keep(m);
          slip.remove();
        };
      } else {
        slip.dataset.passes = '';
        const on = slip.animate([{ transform: at(mid) }, { transform: at(wide + 20) }], {
          duration: HALF,
          easing: 'linear',
          fill: 'forwards',
        });
        on.currentTime = Math.max(0, share - 1) * HALF;
        on.onfinish = () => slip.remove();
      }
    };
  }

  tabs.forEach((t, i) =>
    t.addEventListener('click', () => {
      choose(i);
      if (still) mail.filter((m) => i in m.why).forEach(keep);
      else if (seen) start();
    }),
  );
  choose(0);
  if (still) {
    mail.filter((m) => 0 in m.why).forEach(keep);
    return;
  }
  whileSeen(box, (on) => {
    seen = on;
    clearInterval(timer);
    if (!on) return;
    if (!lane.childElementCount) start();
    timer = window.setInterval(() => document.hidden || send(), HALF / 3);
  });
}
