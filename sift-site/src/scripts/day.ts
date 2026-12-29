import { still, whenSeen } from './motion';

const FROM = 7;
const TO = 21;
const SHOWN = 3;

/** The sun is the control: where it stands decides what the day still holds. */
export function day(): void {
  const section = document.querySelector<HTMLElement>('.day')!;
  const range = section.querySelector('input')!;
  const sun = section.querySelector<SVGGElement>('.day-sun')!;
  const time = section.querySelector('time')!;
  const lists = [...section.querySelectorAll<HTMLElement>('[data-day]')].map((list) =>
    [...list.querySelectorAll<HTMLElement>('li')].map((row) => ({ row, until: Number(row.dataset.until) })),
  );
  let used = false;

  const show = (hour: number) => {
    const t = (hour - FROM) / (TO - FROM);
    sun.setAttribute('transform', `translate(${60 + t * 880} ${250 - Math.sin(Math.PI * t) * 186})`);
    const minutes = Math.round(hour * 12) * 5;
    time.textContent = `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, '0')}`;
    range.setAttribute('aria-valuetext', time.textContent);
    for (const rows of lists) {
      const left = rows.filter((r) => r.until > hour);
      for (const r of rows) {
        const place = left.indexOf(r);
        // “Nobody” is only true when it is the last one.
        const alone = r.until === 99 && r.row.textContent?.startsWith('Nobody') && left.length > 1;
        r.row.dataset.place = place < 0 ? 'gone' : place >= SHOWN || alone ? 'later' : String(place);
      }
    }
  };
  range.addEventListener('input', () => {
    used = true;
    show(Number(range.value) / 60);
  });

  // It rises to the hour it is where the visitor is.
  const now = new Date();
  const here = Math.min(20.4, Math.max(8.2, now.getHours() + now.getMinutes() / 60));
  const rest = (hour: number) => {
    range.value = String(hour * 60);
    show(hour);
  };
  if (still) return rest(here);
  rest(FROM);
  whenSeen(section.querySelector('.day-sky'), () => {
    const start = performance.now();
    const step = (at: number) => {
      if (used) return;
      const p = Math.min(1, (at - start) / 1500);
      rest(FROM + (here - FROM) * (1 - (1 - p) ** 3));
      if (p < 1) requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
  });
}
