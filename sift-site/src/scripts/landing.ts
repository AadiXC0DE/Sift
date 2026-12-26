// The app's own code, not a copy: what works here works in Sift.
import { formatWhen, parseWhen } from '../../../src/features/snooze/when';
import { gallery } from '../../../src/features/themes/gallery';
import sift from '../../../src/features/themes/sift.json';
import { shareTheme, tokens, type Palette, type Theme } from '../../../src/features/themes/theme';
import { siteColors } from '../lib/themes';
import { board } from './board';
import { dress, loadDemo } from './demo';
import { fan } from './fan';
import { gate } from './gate';
import { still, wait, whenSeen, whileSeen, wipe } from './motion';

const $ = <T extends HTMLElement>(what: string) => document.querySelector<T>(what);
const root = document.documentElement;

/* The first screen */
let hop = () => {};
// The app is large. It comes when the mail lies still, or when somebody wants it;
// a picture of it is there from the start.
void Promise.all([import('./fall'), document.fonts.ready]).then(([{ fall }]) => (hop = fall(loadDemo).hop));
addEventListener('load', () => setTimeout(loadDemo, still ? 300 : 3000));
$('.window')!.addEventListener('pointerenter', loadDemo, { once: true });
addEventListener('scroll', loadDemo, { once: true, passive: true });
const ua = navigator.userAgent;
const phone = /Android|iPhone|iPad/.test(ua);
const system = phone ? null : (['Windows', 'Linux', 'Mac'] as const).find((s) => ua.includes(s));
if (system) $('[data-get] span')!.textContent = `Download for ${system}`;

/* The bar takes the color of what is under it. */
const bar = $('#nav')!;
const bands = [...document.querySelectorAll<HTMLElement>('.band')];
const under = () => {
  const on = bands.some((b) => {
    const r = b.getBoundingClientRect();
    return r.top < 40 && r.bottom > 40;
  });
  bar.classList.toggle('on-band', on);
};
addEventListener('scroll', under, { passive: true });
under();

/* Headlines come up word by word. */
if (!still) {
  document.querySelectorAll<HTMLElement>('.landing h2').forEach((h) => {
    let i = 0;
    const words = (node: Node) => {
      for (const child of [...node.childNodes]) {
        if (child.nodeType !== Node.TEXT_NODE) {
          words(child);
          continue;
        }
        const parts = child.textContent!.split(/(\s+)/).filter(Boolean);
        (child as Text).replaceWith(
          ...parts.map((p) => {
            if (!p.trim()) return document.createTextNode(p);
            const word = document.createElement('span');
            word.className = 'word';
            const inner = Object.assign(document.createElement('span'), { textContent: p });
            inner.style.setProperty('--i', String(i++));
            word.append(inner);
            return word;
          }),
        );
      }
    };
    words(h);
    h.dataset.waits = '';
    whenSeen(h, () => delete h.dataset.waits, '0px 0px -4% 0px');
  });
}

/* 27 messages, and the seven that need somebody */
const list = $('.need ol')!;
const flip = $<HTMLButtonElement>('.flip')!;
const show = (on: boolean) => {
  list.toggleAttribute('data-sifted', on);
  flip.setAttribute('aria-pressed', String(on));
  flip.lastElementChild!.textContent = on ? 'As Sift shows it' : 'As it was sent';
};
flip.addEventListener('click', () => show(!list.hasAttribute('data-sifted')));
if (!still) {
  show(false);
  whenSeen(list, () => show(true), '0px 0px -38% 0px');
}

/* Tab */
const letter = $<HTMLFormElement>('#letter')!;
const gap = $<HTMLInputElement>('#gap')!;
const says = $('#letter-says')!;
const key = $('#tab-key')!;
const open = () => /^\[|^\s*$/.test(gap.value);
const taken = () => 'taken' in letter.dataset;
const down = () => {
  key.dataset.down = '';
  setTimeout(() => delete key.dataset.down, 150);
};
const take = async () => {
  down();
  letter.dataset.taken = '';
  says.textContent = 'One gap left. Fill it in, then send.';
  await wait(still ? 0 : 560);
  gap.tabIndex = 0;
  gap.focus({ preventScroll: true });
  gap.select();
};
letter.addEventListener('keydown', (e) => {
  if (e.key !== 'Tab' || e.shiftKey || e.target !== letter || taken()) return;
  e.preventDefault();
  void take();
});
key.addEventListener('click', () => (taken() ? gap.focus() : void take()));
/** As wide as what is in it. */
const fit = () => {
  const pen = document.createElement('canvas').getContext('2d')!;
  pen.font = getComputedStyle(gap).font;
  gap.style.width = `${Math.max(24, pen.measureText(gap.value).width) + 11}px`;
};
void document.fonts.ready.then(fit);
addEventListener('resize', fit);
gap.addEventListener('input', () => {
  fit();
  says.textContent = open() ? 'One gap left. Fill it in, then send.' : 'Ready when you are.';
});
letter.addEventListener('submit', async (e) => {
  e.preventDefault();
  if (!taken()) return void take();
  if (open()) {
    says.textContent = `Sift won’t send this before ${gap.value.trim() || 'the gap'} is filled in.`;
    letter.dataset.shake = '';
    setTimeout(() => delete letter.dataset.shake, 340);
    gap.focus();
    gap.select();
    return;
  }
  letter.dataset.sent = '';
  await wait(still ? 0 : 900);
  gap.value = '[date]';
  fit();
  gap.tabIndex = -1;
  delete letter.dataset.taken;
  delete letter.dataset.sent;
  says.textContent = 'Sent. In Sift you’d have ten seconds to undo it.';
});
// The key asks to be pressed until it was.
whileSeen(key, async (on) => {
  if (still) return;
  key.toggleAttribute('data-calls', on && !taken());
});

/* Themes: for this page and for the app in the window */
const wells = [...document.querySelectorAll<HTMLInputElement>('.wells input')];
const darkSystem = matchMedia('(prefers-color-scheme: dark)');
const isDark = () => (root.dataset.theme ? root.dataset.theme === 'dark' : darkSystem.matches);
let theme: Theme = sift as Theme;
const paint = () => {
  const dark = isDark();
  const own = theme.name === 'Sift';
  const palette = theme[dark ? 'dark' : 'light'];
  for (const [name, value] of Object.entries(siteColors(palette && !own ? tokens(palette, dark) : null))) {
    if (value) root.style.setProperty(name, value);
    else root.style.removeProperty(name);
  }
  // Somebody's own colors stay where they put them, also where text can't be read.
  const shown = palette ?? (sift as Theme)[dark ? 'dark' : 'light']!;
  for (const w of wells) w.value = shown[w.name as keyof Palette];
  looks.show(theme.name, dark);
  dress(own ? null : theme, dark);
};
const looks = fan((name, dark, at) => {
  theme = gallery.find((t) => t.name === name) ?? (sift as Theme);
  wipe(() => {
    // A dark slice is dark on the page as well.
    if (dark !== isDark()) root.dataset.theme = dark ? 'dark' : 'light';
    paint();
  }, at);
});
/** A theme of the visitor's own, for the mode they look at. */
const mix = (palette: Palette) => {
  theme = { name: 'Mine', [isDark() ? 'dark' : 'light']: palette };
};
const current = () => Object.fromEntries(wells.map((w) => [w.name, w.value])) as unknown as Palette;
wells.forEach((w) =>
  w.addEventListener('input', () => {
    mix(current());
    paint();
  }),
);
$('#shuffle')!.addEventListener('click', (e) => {
  // Anywhere on the wheel but between orange and olive.
  const hue = (95 + Math.random() * 285) % 360;
  const second = (hue + 150 + Math.random() * 60) % 360;
  const hex = (h: number, s: number, l: number) => {
    const a = s * Math.min(l, 1 - l);
    const f = (n: number) =>
      l - a * Math.max(-1, Math.min(((n + h / 30) % 12) - 3, 9 - ((n + h / 30) % 12), 1));
    return `#${[0, 8, 4]
      .map((n) =>
        Math.round(f(n) * 255)
          .toString(16)
          .padStart(2, '0'),
      )
      .join('')}`;
  };
  mix(
    isDark()
      ? {
          background: hex(hue, 0.3, 0.09),
          text: hex(hue, 0.35, 0.92),
          sidebar: hex(hue, 0.32, 0.14),
          accent: hex(second, 0.85, 0.68),
        }
      : {
          background: hex(hue, 0.6, 0.985),
          text: hex(hue, 0.4, 0.14),
          sidebar: hex(hue, 0.55, 0.94),
          accent: hex(second, 0.72, 0.44),
        },
  );
  wipe(paint, e);
});
const copy = $('#copy-theme')!;
copy.addEventListener('click', async () => {
  await navigator.clipboard.writeText(shareTheme({ ...theme, name: theme.name }));
  copy.textContent = 'Copied. Paste it in Settings, Appearance';
  setTimeout(() => (copy.textContent = 'Copy it for Sift'), 3200);
});
darkSystem.addEventListener('change', paint);
new MutationObserver(paint).observe(root, { attributes: true, attributeFilter: ['data-theme'] });
paint();
// Light or dark is pressed right above the pile, which takes a jump.
$('#theme-toggle')?.addEventListener('click', () => hop());

board();
gate();

/* Snooze: a week, and a message that lands on the time that was typed */
const input = $<HTMLInputElement>('#snooze-when')!;
const output = $('#snooze-out')!;
const week = $('.week')!;
const land = $('.week .slip')!;
const DAY = 86_400_000;
const midnight = (ms: number) => new Date(ms).setHours(0, 0, 0, 0);
const work = () => {
  const at = parseWhen(input.value);
  const text = at ? formatWhen(at) : '';
  output.textContent = text ? text[0].toUpperCase() + text.slice(1) : 'Sift would ask you to rephrase that';
  output.toggleAttribute('data-unknown', !at);
  week.toggleAttribute('data-unknown', !at);
  if (!at) return;
  const today = midnight(Date.now());
  const ahead = Math.round((midnight(at) - today) / DAY);
  // This week if it is in it, and otherwise the days around it.
  const first = ahead < 7 ? 0 : ahead - 3;
  week.querySelectorAll<HTMLElement>('li').forEach((li, i) => {
    const d = new Date(today);
    d.setDate(d.getDate() + first + i);
    const [day, date] = li.children;
    day.textContent = first + i === 0 ? 'Today' : d.toLocaleDateString('en', { weekday: 'short' });
    date.textContent = String(d.getDate());
    li.toggleAttribute('data-on', first + i === ahead);
  });
  const when = new Date(at);
  const hours = when.getHours() + when.getMinutes() / 60;
  land.style.setProperty('--day', String(ahead - first));
  land.style.setProperty('--hour', String(Math.max(0, Math.min(1, (hours - 7) / 14))));
  land.textContent = when.toLocaleTimeString('en', { hour: 'numeric', minute: '2-digit' });
};
input.addEventListener('input', work);
document.querySelectorAll<HTMLButtonElement>('[data-when]').forEach((b) =>
  b.addEventListener('click', () => {
    input.value = b.dataset.when!;
    work();
  }),
);
$('#snooze')!.addEventListener('submit', (e) => e.preventDefault());
work();

/* Lists */
const lists = $('.lists')!;
const leave = $<HTMLButtonElement>('#leave')!;
const sum = $('.lists strong')!;
const total = Number(sum.textContent);
leave.addEventListener('click', async () => {
  const gone = 'left' in lists.dataset;
  lists.toggleAttribute('data-left', !gone);
  leave.textContent = gone ? 'Leave all three' : 'Bring them back';
  const [from, to] = gone ? [0, total] : [total, 0];
  const start = performance.now();
  const tick = (now: number) => {
    const p = still ? 1 : Math.min(1, (now - start) / 620);
    sum.textContent = String(Math.round(from + (to - from) * (1 - (1 - p) ** 3)));
    if (p < 1) requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
});

/* The way a message takes. Every stop on it that isn't yours keeps a copy. */
for (const route of document.querySelectorAll<HTMLElement>('.route')) {
  const track = route.querySelector('ol')!;
  const stops = [...track.children] as HTMLElement[];
  const last = Number(route.dataset.last);
  if (still) continue;
  let timer = 0;
  const run = async () => {
    if (document.hidden || getComputedStyle(track).gridTemplateColumns.split(' ').length < 3) return;
    const mail = document.createElement('i');
    track.append(mail);
    const x = (i: number) => stops[i].offsetLeft;
    for (let i = 1; i <= last; i++) {
      await mail
        .animate([{ transform: `translateX(${x(i - 1)}px)` }, { transform: `translateX(${x(i)}px)` }], {
          duration: 620,
          easing: 'cubic-bezier(0.645, 0.045, 0.355, 1)',
          fill: 'forwards',
        })
        .finished.catch(() => {});
      const copies = stops[i].querySelector('.copies');
      if (copies && copies.children.length < 14) copies.append(document.createElement('b'));
      if (i < last) await wait(110);
    }
    mail.remove();
  };
  whileSeen(track, (on) => {
    clearInterval(timer);
    if (!on) return;
    void run();
    timer = window.setInterval(run, 950);
  });
}

/* Buttons lean towards the pointer a little. */
if (!still && matchMedia('(hover: hover) and (pointer: fine)').matches) {
  document.querySelectorAll<HTMLElement>('.btn-big, .bigkey').forEach((b) => {
    b.addEventListener('pointermove', (e) => {
      const r = b.getBoundingClientRect();
      b.style.translate = `${(e.clientX - r.left - r.width / 2) * 0.14}px ${(e.clientY - r.top - r.height / 2) * 0.22}px`;
    });
    b.addEventListener('pointerleave', () => (b.style.translate = ''));
  });
}
