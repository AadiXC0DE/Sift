/**
 * A keyboard that does to a message what it does in Sift. The visitor's own
 * keys work too. Until somebody presses one, it plays by itself.
 */
import { still, wait, whileSeen } from './motion';

const MAIL = [
  ['Jonas Weber', 'Contract for the second phase', 'Signed copy attached; sign yours this week'],
  ['Mei Tanaka', 'Notes on the booking screens', 'Three changes, and is Thursday at three good?'],
  ['Print Works', 'Invoice 2071 is due on Friday', '€1,840, due Friday'],
  ['Karin Lindqvist', 'Sunday lunch?', 'Lunch at one, fish soup, brother in town'],
  ['Priya Raman', 'Offsite in May', 'Confirm the budget and send the guest list'],
];
const OUT = 'cubic-bezier(0.5, 0, 0.75, 0)';
const IN = 'cubic-bezier(0.23, 1, 0.32, 1)';

export function board(): void {
  const section = document.querySelector<HTMLElement>('.board')!;
  const card = section.querySelector<HTMLElement>('.card')!;
  const verb = section.querySelector<HTMLElement>('.verb')!;
  const part = (what: string) => card.querySelector<HTMLElement>(what)!;
  const caps = new Map(
    [...section.querySelectorAll<HTMLElement>('[data-key]')].map((k) => [k.dataset.key!, k]),
  );
  let at = 0;

  const say = (words: string) => {
    if (verb.textContent === words) return;
    verb.replaceChildren(Object.assign(document.createElement('span'), { textContent: words }));
  };
  const extra = (words: string, kind = '') => {
    const line = part('.card-extra');
    line.dataset.kind = kind;
    line.replaceChildren(
      ...(words ? [Object.assign(document.createElement('span'), { textContent: words })] : []),
    );
  };
  const fill = () => {
    const [from, subject] = MAIL[at];
    part('.card-face').textContent = from
      .split(' ')
      .map((w) => w[0])
      .join('');
    part('b').textContent = from;
    part('.card-subject').textContent = subject;
    card.removeAttribute('data-star');
    card.removeAttribute('data-read');
    part('.card-tag').textContent = '';
    extra('');
  };
  const move = (frames: Keyframe[], duration: number, easing = IN) =>
    still ? undefined : card.animate(frames, { duration, easing });
  const here = { transform: 'none', opacity: 1 };
  /** This one goes, the next one comes. */
  const leaves = async (to: Keyframe, step = 1) => {
    await move([here, { ...to, opacity: 0 }], 190, OUT)?.finished.catch(() => {});
    at = (at + step + MAIL.length) % MAIL.length;
    fill();
    move([{ transform: `translateY(${step > 0 ? 34 : -34}px)`, opacity: 0 }, here], 300);
  };
  const tag = (name: string) => (part('.card-tag').textContent = name);

  const does: Record<string, [string, () => void | Promise<void>]> = {
    e: ['Archive', () => leaves({ transform: 'translateX(46%) rotate(4deg)' })],
    h: ['Snooze until Monday', () => leaves({ transform: 'translateY(-90px) scale(0.6)' })],
    '#': ['Trash', () => leaves({ transform: 'translateY(120px) rotate(-9deg) scale(0.9)' })],
    j: ['Next', () => leaves({ transform: 'translateY(-34px)' })],
    k: ['Back', () => leaves({ transform: 'translateY(34px)' }, -1)],
    z: ['Undo', () => leaves({ transform: 'translateX(-20%)' }, -1)],
    s: ['Star', () => void card.toggleAttribute('data-star')],
    l: ['Label', () => void tag('Clients')],
    r: ['Reply', () => extra('Thanks, that works for me. I’ll send it back by Friday.', 'reply')],
    m: ['Sum it up', () => extra(MAIL[at][2], 'sum')],
    i: ['Who is this?', () => extra('Last wrote Tuesday. You meet on Friday at ten.', 'who')],
    c: [
      'Write',
      () => {
        part('.card-face').textContent = '';
        part('b').textContent = 'New message';
        part('.card-subject').textContent = '';
        extra('');
        move([{ transform: 'translateY(24px)', opacity: 0 }, here], 300);
      },
    ],
    '/': ['Find or ask', () => extra('“When can I end the contract?” Twelve weeks before June.', 'who')],
    ';': ['Template', () => extra('Hi Jonas, thanks for your message. I’ll be back on [date].', 'reply')],
    y: [
      'Your own: label, read, archive',
      async () => {
        tag('Invoices');
        await wait(220);
        card.dataset.read = '';
        await wait(260);
        await leaves({ transform: 'translateX(46%) rotate(4deg)' });
      },
    ],
  };
  // On most keyboards # is Shift and 3.
  const same: Record<string, string> = { backspace: '#', delete: '#', arrowdown: 'j', arrowup: 'k' };

  let busy = false;
  /** Pressed while something was still moving. */
  let waiting: string | null = null;
  async function press(key: string): Promise<void> {
    const cap = caps.get(key);
    const act = does[key];
    if (cap) {
      cap.dataset.down = '';
      setTimeout(() => delete cap.dataset.down, 170);
    }
    if (!act) return;
    if (busy) {
      waiting = key;
      return;
    }
    busy = true;
    section.querySelector('[data-lit]')?.removeAttribute('data-lit');
    if (cap) cap.dataset.lit = '';
    say(act[0]);
    try {
      await act[1]();
    } finally {
      busy = false;
    }
    if (waiting) {
      const next = waiting;
      waiting = null;
      await press(next);
    }
  }

  let yours = false;
  let seen = false;
  addEventListener('keydown', (e) => {
    const t = e.target as HTMLElement;
    if (!seen || e.ctrlKey || e.metaKey || e.altKey || t.closest?.('input, textarea, .letter')) return;
    const key = same[e.key.toLowerCase()] ?? e.key.toLowerCase();
    if (!caps.has(key)) return;
    yours = true;
    void press(key);
  });
  section.addEventListener('pointerdown', (e) => {
    const cap = (e.target as Element).closest<HTMLElement>('[data-key]');
    if (!cap) return;
    yours = true;
    void press(cap.dataset.key!);
  });
  // For who gets there with Tab: a key is a button.
  section.addEventListener('click', (e) => {
    const cap = (e.target as Element).closest<HTMLElement>('button[data-key]');
    if (cap && e.detail === 0) void press(cap.dataset.key!);
  });

  fill();
  const tour = ['e', 's', 'm', 'h', 'l', 'r', 'z', 'y', 'i', ';'];
  let next = 0;
  let touring = false;
  whileSeen(section.querySelector('.desk')!, async (on) => {
    seen = on;
    if (!on || yours || touring || still) return;
    touring = true;
    while (seen && !yours) {
      void press(tour[next++ % tour.length]);
      await wait(1500);
    }
    touring = false;
  });
}
