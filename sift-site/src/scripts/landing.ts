// The app's own code, not a copy: what works here works in Sift.
import { formatWhen, parseWhen } from '../../../src/features/snooze/when';
import { gallery } from '../../../src/features/themes/gallery';
import { tokens } from '../../../src/features/themes/theme';
import { siteColors, slug } from '../lib/themes';
import { dress, loadDemo } from './demo';
import { still, wait, whenSeen } from './motion';
import { pile } from './pile';

const $ = <T extends HTMLElement>(what: string) => document.querySelector<T>(what);

/* The hero */
void document.fonts.ready.then(pile);
const idle = window.requestIdleCallback ?? ((f: () => void) => setTimeout(f, 600));
addEventListener('load', () => idle(loadDemo));
const system = /Windows/.test(navigator.userAgent)
  ? 'Windows'
  : /Android|iPhone|iPad/.test(navigator.userAgent)
    ? null
    : /Linux|X11/.test(navigator.userAgent)
      ? 'Linux'
      : /Mac/.test(navigator.userAgent)
        ? 'Mac'
        : null;
if (system) $('[data-get]')!.textContent = `Download for ${system}`;

/* What each message wants */
const list = $('.need ol')!;
const flip = $<HTMLButtonElement>('.flip')!;
const sift = (on: boolean) => {
  list.toggleAttribute('data-sifted', on);
  flip.setAttribute('aria-pressed', String(on));
  flip.lastElementChild!.textContent = on ? 'As Sift shows it' : 'As it was sent';
};
flip.addEventListener('click', () => sift(!list.hasAttribute('data-sifted')));
if (!still) {
  sift(false);
  whenSeen(list, () => void wait(700).then(() => sift(true)), 0.45);
}

/* Tab */
const letter = $<HTMLFormElement>('#letter')!;
const gap = $<HTMLInputElement>('#gap')!;
const says = $('#letter-says')!;
const key = $('#tab-key')!;
const open = () => /^\[|^\s*$/.test(gap.value);
const take = async () => {
  letter.dataset.taken = '';
  says.textContent = 'One gap left. Fill it in, then send.';
  await wait(still ? 0 : 760);
  gap.tabIndex = 0;
  gap.focus({ preventScroll: true });
  gap.select();
};
letter.addEventListener('keydown', (e) => {
  if (e.key !== 'Tab' || e.shiftKey || e.target !== letter || 'taken' in letter.dataset) return;
  e.preventDefault();
  key.dataset.down = '';
  setTimeout(() => delete key.dataset.down, 140);
  void take();
});
key.addEventListener('click', () => ('taken' in letter.dataset ? gap.focus() : void take()));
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
  if (!('taken' in letter.dataset)) return void take();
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

/* Themes: for this page and for the app in the window */
const root = document.documentElement;
const buttons = document.querySelectorAll<HTMLButtonElement>('[data-theme-name]');
const darkSystem = matchMedia('(prefers-color-scheme: dark)');
let chosen = 'Sift';
const paint = () => {
  const dark = root.dataset.theme ? root.dataset.theme === 'dark' : darkSystem.matches;
  const mode = dark ? 'dark' : 'light';
  const theme = gallery.find((t) => t.name === chosen) ?? null;
  const palette = theme?.[mode];
  for (const [name, value] of Object.entries(siteColors(palette ? tokens(palette, dark) : null))) {
    if (value) root.style.setProperty(name, value);
    else root.style.removeProperty(name);
  }
  buttons.forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.themeName === chosen)));
  // Only the one that shows is loaded.
  const picture = $<HTMLImageElement>(`.yours-shot .on-${mode}`);
  if (picture) picture.src = `/theme-${slug(chosen)}-${mode}.webp`;
  dress(theme, dark);
};
buttons.forEach((b) =>
  b.addEventListener('click', () => {
    chosen = b.dataset.themeName ?? 'Sift';
    paint();
  }),
);
darkSystem.addEventListener('change', paint);
new MutationObserver(paint).observe(root, { attributes: true, attributeFilter: ['data-theme'] });
paint();

/* A tab described in words */
const sorter = $('.sorter')!;
const mail = [...sorter.querySelectorAll<HTMLElement>('.sorter-mail > span')];
const count = $('.sorter-tab small')!;
let sorting = false;
const sort = async () => {
  if (sorting) return;
  sorting = true;
  mail.forEach((m) => delete m.dataset.seen);
  count.textContent = '0';
  await wait(still ? 0 : 500);
  let found = 0;
  for (const m of mail) {
    m.dataset.seen = '';
    if ('in' in m.dataset) count.textContent = String(++found);
    await wait(still ? 0 : 420);
  }
  sorting = false;
};
sorter.addEventListener('click', () => void sort());
whenSeen(sorter, () => void sort(), 0.8);

/* One key, several steps */
const combo = $('.combo')!;
const steps = [...combo.querySelectorAll('li')];
steps.forEach((s) => (s.dataset.text = s.textContent!));
let playing = false;
const runSteps = async () => {
  if (playing) return;
  playing = true;
  steps.forEach((s) => delete s.dataset.done);
  await wait(still ? 0 : 260);
  combo.dataset.run = '';
  await wait(120);
  delete combo.dataset.run;
  for (const s of steps) {
    s.dataset.done = '';
    await wait(still ? 0 : 170);
  }
  playing = false;
};
combo.addEventListener('click', () => void runSteps());
whenSeen(combo, () => void runSteps(), 0.9);

/* Snooze */
const input = $<HTMLInputElement>('#snooze-when')!;
const output = $('#snooze-out')!;
const work = () => {
  const at = parseWhen(input.value);
  const text = at ? formatWhen(at) : '';
  output.textContent = text ? text[0].toUpperCase() + text.slice(1) : 'Sift would ask you to rephrase that';
  output.toggleAttribute('data-unknown', !at);
};
input.addEventListener('input', work);
$('#snooze')!.addEventListener('submit', (e) => e.preventDefault());
work();

/* Lists */
const lists = $('.lists')!;
const leave = $<HTMLButtonElement>('#leave')!;
lists.querySelectorAll<HTMLElement>('li').forEach((li, i) => li.style.setProperty('--i', String(i)));
leave.addEventListener('click', async () => {
  if ('left' in lists.dataset) return;
  lists.dataset.left = '';
  leave.textContent = 'Left. 105 fewer a year';
  await wait(3200);
  delete lists.dataset.left;
  leave.textContent = 'Leave all three';
});

/* The way a message takes */
whenSeen(
  $('.routes'),
  () => {
    if (still) return;
    for (const route of document.querySelectorAll<HTMLElement>('.route')) {
      const own = route.classList.contains('route-sift');
      const track = route.querySelector('ol')!;
      const mail = document.createElement('i');
      track.append(mail);
      const far = track.clientWidth * (own ? 0.25 : 0.75);
      const stops = own ? [0, 1] : [0, 1 / 3, 1 / 3, 2 / 3, 2 / 3, 1];
      const offsets = own ? [0, 1] : [0, 0.22, 0.4, 0.6, 0.78, 1];
      mail.animate(
        stops.map((s, i) => ({
          transform: `translateX(${s * far}px)`,
          offset: offsets[i],
          easing: 'cubic-bezier(0.645, 0.045, 0.355, 1)',
        })),
        { duration: own ? 900 : 4200, delay: 300, iterations: 3, fill: 'both' },
      );
    }
  },
  0.5,
);
