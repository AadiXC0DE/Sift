/**
 * The themes. The section takes on the one somebody points at, with a window
 * of Sift in it; the whole page does when they press it.
 */
import { gallery } from '../../../src/features/themes/gallery';
import sift from '../../../src/features/themes/sift.json';
import { PARTS, shareTheme, tokens, type Palette, type Theme } from '../../../src/features/themes/theme';
import { siteColors } from '../lib/themes';
import { still, wait, whileSeen, wipe } from './motion';

const root = document.documentElement;
const darkSystem = matchMedia('(prefers-color-scheme: dark)');
export const isDark = () => (root.dataset.theme ? root.dataset.theme === 'dark' : darkSystem.matches);
const Own = sift as Theme;
/** These show their light side first. */
const LIGHT = new Set(['Harbor', 'Moss']);
/** From day to night, for those who only look. */
const TOUR = ['Harbor', 'Moss', 'Nord', 'Tokyo Night', 'Catppuccin'];

const colors = (on: HTMLElement, theme: Theme, dark: boolean, plain: boolean) => {
  const palette = theme[dark ? 'dark' : 'light'];
  const next = siteColors(plain || !palette ? null : tokens(palette, dark));
  for (const [name, value] of Object.entries(next)) {
    if (value) on.style.setProperty(name, value);
    else on.style.removeProperty(name);
  }
};

/** `changed`: the page has these colors now. */
export function looks(changed: (theme: Theme | null, dark: boolean) => void): void {
  const section = document.querySelector<HTMLElement>('.yours')!;
  const look = section.querySelector<HTMLElement>('.look')!;
  const names = [...section.querySelectorAll<HTMLButtonElement>('[data-theme-name]')];
  const mark = section.querySelector<HTMLElement>('.themes-mark')!;
  const wells = [...section.querySelectorAll<HTMLInputElement>('.wells input')];
  const find = (name: string) => gallery.find((t) => t.name === name) ?? Own;
  let theme = Own;
  let shown: [Theme, boolean] | null = null;

  /** The section only. */
  function show(next: Theme, dark: boolean): void {
    if (shown?.[0] === next && shown[1] === dark) return;
    shown = [next, dark];
    // Sift's own colors on a page that has them are those of the page.
    colors(section, next, dark, next === Own && theme === Own && dark === isDark());
    const palette = next[dark ? 'dark' : 'light'] ?? Own[dark ? 'dark' : 'light']!;
    for (const [name, value] of Object.entries(tokens(palette, dark))) look.style.setProperty(name, value);
    look.style.colorScheme = dark ? 'dark' : 'light';
    for (const w of wells) if (w !== document.activeElement) w.value = palette[w.name as keyof Palette];
    const at = names.findIndex((b) => b.dataset.themeName === next.name);
    names.forEach((b, i) => b.toggleAttribute('data-near', i === at));
    mark.toggleAttribute('data-off', at < 0);
    if (at >= 0) {
      mark.style.transform = `translate(${names[at].offsetLeft}px, ${names[at].offsetTop}px)`;
      mark.style.height = `${names[at].offsetHeight}px`;
    }
  }
  const back = () => show(theme, isDark());

  /** The whole page. */
  const paint = () => {
    const dark = isDark();
    colors(root, theme, dark, theme === Own);
    names.forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.themeName === theme.name)));
    shown = null;
    back();
    changed(theme === Own ? null : theme, dark);
  };
  const wear = (next: Theme, dark: boolean, at?: MouseEvent) =>
    wipe(() => {
      theme = next;
      if (dark !== isDark()) root.dataset.theme = dark ? 'dark' : 'light';
      paint();
    }, at);

  let touched = false;
  const side = (t: Theme) => (t === theme || t === Own ? isDark() : !LIGHT.has(t.name));
  names.forEach((b) => {
    const own = find(b.dataset.themeName!);
    const peek = () => {
      touched = true;
      show(own, side(own));
    };
    b.addEventListener('pointerenter', (e) => e.pointerType === 'mouse' && peek());
    b.addEventListener('focus', () => b.matches(':focus-visible') && peek());
    b.addEventListener('blur', back);
    b.addEventListener('click', (e) => {
      touched = true;
      wear(own, side(own), e);
    });
  });
  section.querySelector('.themes')!.addEventListener('pointerleave', back);

  /* Colors of the visitor's own, for the mode they look at */
  const mine = (palette: Palette): Theme => ({ name: 'Mine', [isDark() ? 'dark' : 'light']: palette });
  wells.forEach((w) =>
    w.addEventListener('input', () => {
      touched = true;
      theme = mine(Object.fromEntries(wells.map((x) => [x.name, x.value])) as unknown as Palette);
      paint();
    }),
  );
  section.querySelector('#shuffle')!.addEventListener('click', (e) => {
    touched = true;
    // Anywhere on the wheel but between orange and olive.
    const hue = (95 + Math.random() * 285) % 360;
    const second = (hue + 150 + Math.random() * 60) % 360;
    const dark = isDark();
    const palette = dark
      ? [hsl(hue, 0.3, 0.09), hsl(hue, 0.35, 0.92), hsl(hue, 0.32, 0.14), hsl(second, 0.85, 0.68)]
      : [hsl(hue, 0.6, 0.985), hsl(hue, 0.4, 0.14), hsl(hue, 0.55, 0.94), hsl(second, 0.72, 0.44)];
    wear(
      mine(Object.fromEntries(PARTS.map((p, i) => [p, palette[i]])) as unknown as Palette),
      dark,
      e as MouseEvent,
    );
  });
  const copy = section.querySelector<HTMLElement>('#copy-theme')!;
  copy.addEventListener('click', async () => {
    await navigator.clipboard.writeText(shareTheme(theme));
    copy.textContent = 'Copied. Paste it in Settings, Appearance';
    setTimeout(() => (copy.textContent = 'Copy it for Sift'), 3200);
  });

  darkSystem.addEventListener('change', paint);
  new MutationObserver(paint).observe(root, { attributes: true, attributeFilter: ['data-theme'] });
  addEventListener('resize', () => {
    shown = null;
    back();
  });
  void document.fonts.ready.then(() => {
    shown = null;
    back();
  });
  paint();

  /* Once around, for who only looks. It ends where it began. */
  let seen = false;
  let toured = false;
  whileSeen(look, async (on) => {
    seen = on;
    if (!on || toured || still) return;
    toured = true;
    for (const name of TOUR) {
      if (touched || !seen) break;
      show(find(name), side(find(name)));
      await wait(1700);
    }
    if (!touched) back();
  });
}

function hsl(h: number, s: number, l: number): string {
  const a = s * Math.min(l, 1 - l);
  const part = (n: number) => {
    const k = (n + h / 30) % 12;
    const value = l - a * Math.max(-1, Math.min(k - 3, 9 - k, 1));
    return Math.round(value * 255)
      .toString(16)
      .padStart(2, '0');
  };
  return `#${part(0)}${part(8)}${part(4)}`;
}
