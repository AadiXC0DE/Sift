import { still, wait, whenSeen } from './motion';

const OUT = 'cubic-bezier(0.23, 1, 0.32, 1)';

/** What somebody needs flies out of the message and onto the card. */
export function picks(): void {
  const section = document.querySelector<HTMLElement>('.picks')!;
  const names = [...section.querySelectorAll<HTMLButtonElement>('.picks-names button')];
  const all = [...section.querySelectorAll<HTMLElement>('article')];
  let turn = 0;

  const fly = async (article: HTMLElement) => {
    const now = ++turn;
    section.querySelectorAll('.picks-flying').forEach((f) => f.remove());
    delete article.dataset.done;
    const places = [...article.querySelectorAll<HTMLElement>('.picks-card [data-part]')];
    if (still) return void (article.dataset.done = '');
    for (const place of places) place.style.opacity = '0';
    await wait(420);
    if (turn !== now) return;
    article.dataset.done = '';
    const frame = article.getBoundingClientRect();
    await Promise.all(
      places.map(async (place, i) => {
        const mark = article.querySelector<HTMLElement>(`mark[data-part='${place.dataset.part}']`)!;
        // The last line of a phrase that is broken over two.
        const from = [...mark.getClientRects()].at(-1)!;
        const to = place.getBoundingClientRect();
        const flying = document.createElement('span');
        flying.className = 'picks-flying';
        flying.textContent = place.textContent;
        // One by one: the short form is empty when the figures are set apart.
        const { fontFamily, fontSize, fontWeight, lineHeight, letterSpacing, fontVariantNumeric, color } =
          getComputedStyle(place);
        Object.assign(flying.style, { fontFamily, fontSize, fontWeight, lineHeight, letterSpacing });
        Object.assign(flying.style, { fontVariantNumeric, color });
        flying.style.left = `${to.left - frame.left}px`;
        flying.style.top = `${to.top - frame.top}px`;
        article.append(flying);
        const size = from.height / to.height;
        await flying
          .animate(
            [
              {
                transform: `translate(${from.left - to.left}px, ${from.top - to.top}px) scale(${size})`,
                opacity: 0,
              },
              { opacity: 1, offset: 0.12 },
              { transform: 'none', opacity: 1 },
            ],
            { duration: 780, delay: i * 90, easing: OUT, fill: 'both' },
          )
          .finished.catch(() => {});
        flying.remove();
        if (turn === now) place.style.opacity = '';
      }),
    );
  };

  const show = (i: number) => {
    all.forEach((a, k) => (a.hidden = k !== i));
    names.forEach((n, k) => n.setAttribute('aria-pressed', String(k === i)));
    all.forEach((a) => a.querySelectorAll<HTMLElement>('[data-part]').forEach((p) => (p.style.opacity = '')));
    void fly(all[i]);
  };
  names.forEach((n, i) => n.addEventListener('click', () => show(i)));
  whenSeen(
    section.querySelector('.picks-stage'),
    () => void fly(all.find((a) => !a.hidden)!),
    '0px 0px -30% 0px',
  );
}

/** A sum of the lines that count. It runs to the next number, and is exact when it stands. */
export function paid(): void {
  const section = document.querySelector<HTMLElement>('.paid')!;
  const sum = section.querySelector<HTMLOutputElement>('.paid-sum')!;
  const lines = [...section.querySelectorAll<HTMLButtonElement>('[data-cents]')];
  const say = (cents: number) => (cents / 100).toLocaleString('en', { style: 'currency', currency: 'EUR' });
  const total = () =>
    lines.reduce((n, l) => n + (l.getAttribute('aria-pressed') === 'true' ? Number(l.dataset.cents) : 0), 0);
  let shown = total();
  let frame = 0;
  const run = (from: number, to: number, ms: number) => {
    cancelAnimationFrame(frame);
    const start = performance.now();
    const tick = (now: number) => {
      const p = still ? 1 : Math.min(1, (now - start) / ms);
      shown = Math.round(from + (to - from) * (1 - (1 - p) ** 4));
      sum.textContent = say(shown);
      if (p < 1) frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
  };
  for (const line of lines) {
    line.addEventListener('click', () => {
      line.setAttribute('aria-pressed', String(line.getAttribute('aria-pressed') !== 'true'));
      run(shown, total(), 420);
    });
  }
}
