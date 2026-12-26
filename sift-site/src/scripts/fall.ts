/**
 * Mail falls on the headline and onto the window. What nobody waits for stays
 * on top; what needs somebody goes through, into the app. All of it can be
 * stirred with the pointer, picked up and thrown.
 */
import Matter from 'matter-js';
import { Spring, still, whileSeen } from './motion';

const { Bodies, Body, Composite, Constraint, Engine, Events, Sleeping } = Matter;
const SLIP = 1;
const LETTER = 2;
const EDGE = 4;
const STEP = 1000 / 60;

interface Slip {
  el: HTMLElement;
  body: Matter.Body;
  w: number;
  h: number;
  /** Goes through the window's edge. */
  needs: boolean;
  after: number;
}

/** The same fall on every visit. */
function numbers(seed: number): () => number {
  return () => (seed = (seed * 16807) % 2147483647) / 2147483647;
}

/** `calm` is told once, when all of it lies there. */
export function fall(calm: () => void): { hop: () => void } {
  const hero = document.querySelector<HTMLElement>('.hero')!;
  const sky = document.querySelector<HTMLElement>('.sky')!;
  const window_ = document.querySelector<HTMLElement>('.window')!;
  const letters = [...document.querySelectorAll<HTMLElement>('.hero h1 span[data-letter]')];
  const engine = Engine.create({ enableSleeping: true });
  engine.gravity.y = 1.5;
  let slips: Slip[] = [];
  const dips = letters.map(() => new Spring(0, 0, 420, 15));
  let held: Matter.Constraint | null = null;
  let time = 0;
  /** Where the words end, and where the window begins. */
  let words = 0;
  let floor = 0;

  const collide = (needs: boolean) => ({ category: SLIP, mask: needs ? LETTER : SLIP | LETTER | EDGE });

  function build(): void {
    Composite.clear(engine.world, false);
    time = 0;
    const next = numbers(11);
    const box = hero.getBoundingClientRect();
    const win = window_.getBoundingClientRect();
    // Of its place, not of the window, which may still be coming in.
    floor = document.querySelector('.stage')!.getBoundingClientRect().top - box.top;
    words = document.querySelector('.hero-copy')!.getBoundingClientRect().bottom - box.top + 8;
    const left = win.left - box.left;
    const edge = (x: number, y: number, w: number, h: number) =>
      Bodies.rectangle(x, y, w, h, {
        isStatic: true,
        friction: 0.7,
        collisionFilter: { category: EDGE, mask: SLIP },
      });
    Composite.add(engine.world, [
      edge(left + win.width / 2, floor + 60, win.width, 120),
      edge(-30, 0, 60, 6000),
      edge(box.width + 30, 0, 60, 6000),
    ]);
    // Letters are as high as their ink, not as their line.
    const pen = document.createElement('canvas').getContext('2d')!;
    const style = getComputedStyle(letters[0]);
    pen.font = `${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
    letters.forEach((el, i) => {
      const r = el.getBoundingClientRect();
      const ink = pen.measureText(el.textContent!);
      const line = pen.measureText('M');
      // The baseline sits where the line puts it: the ink of a capital is centered closely enough.
      const base = r.top - box.top + r.height / 2 + line.actualBoundingBoxAscent / 2;
      const high = ink.actualBoundingBoxAscent;
      if (high < 20) return;
      Composite.add(
        engine.world,
        Bodies.rectangle(r.left - box.left + r.width / 2, base - high / 2, r.width * 0.86, high, {
          isStatic: true,
          restitution: 0.4,
          chamfer: { radius: Math.min(12, r.width * 0.2) },
          collisionFilter: { category: LETTER, mask: SLIP },
          plugin: { letter: i },
        }),
      );
    });
    const all = [...sky.querySelectorAll<HTMLElement>('.slip')];
    const few = box.width < 760;
    const rest = all.filter((s) => !s.classList.contains('slip-needs')).slice(0, few ? 5 : 24);
    const needs = all.filter((s) => s.classList.contains('slip-needs')).slice(0, few ? 3 : 7);
    all.forEach((s) => (s.style.visibility = 'hidden'));
    const order: [HTMLElement, boolean][] = rest.map((s) => [s, false]);
    needs.forEach((s, i) => order.splice(1 + i * Math.ceil(order.length / needs.length), 0, [s, true]));
    slips = order.map(([el, need], i) => {
      const w = el.offsetWidth;
      const h = el.offsetHeight;
      const x = left + w / 2 + next() * Math.max(1, win.width - w);
      const body = Bodies.rectangle(x, -40 - next() * 40, w, h, {
        angle: (next() - 0.5) * 0.7,
        restitution: 0.28,
        friction: 0.16,
        frictionAir: 0.014,
        chamfer: { radius: 4 },
        collisionFilter: collide(need),
      });
      // Hard to turn over, so that what lies there can be read.
      Body.setInertia(body, body.inertia * 1.7);
      Body.setAngularVelocity(body, (next() - 0.5) * 0.04);
      return { el, body, w, h, needs: need, after: i * 62 };
    });
  }

  // A letter gives way when something lands on it, and lets it pass after that.
  const passing = new Map<Matter.Body, number>();
  Events.on(engine, 'collisionStart', ({ pairs }) => {
    for (const { bodyA, bodyB } of pairs) {
      const letter = [bodyA, bodyB].find((b) => b.plugin?.letter !== undefined);
      if (!letter) continue;
      const slip = letter === bodyA ? bodyB : bodyA;
      dips[letter.plugin.letter].v += Math.min(420, Math.abs(slip.velocity.y) * 38);
      if (!passing.has(slip)) passing.set(slip, time + 260);
    }
  });

  const inTheWay = (s: Slip) =>
    s.body.plugin.in &&
    !s.needs &&
    s.body !== held?.bodyB &&
    s.body.bounds.min.y < words &&
    s.body.position.y < floor;

  function step(): void {
    time += STEP;
    for (const s of slips) {
      if (s.after <= time && !s.body.plugin.in) {
        s.body.plugin.in = true;
        Composite.add(engine.world, s.body);
        s.el.style.visibility = 'visible';
      }
      if (s.body.plugin.in && s.body.position.y > (s.needs ? floor + 60 : hero.offsetHeight + 60)) {
        Composite.remove(engine.world, s.body);
        s.el.style.visibility = 'hidden';
      }
    }
    for (const [body, until] of passing) {
      if (time < until) continue;
      body.collisionFilter.mask! &= ~LETTER;
      Sleeping.set(body, false);
      passing.delete(body);
    }
    // Nothing stays lying on the words. What does is pushed off, and if that
    // doesn't help it goes through as well.
    for (const s of slips) {
      if (!inTheWay(s) || s.body.speed > 0.6) continue;
      const { body } = s;
      const tries = (body.plugin.tries = (body.plugin.tries ?? 0) + 1);
      if (tries % 10) continue;
      Sleeping.set(body, false);
      if (tries > 20) {
        s.needs = true;
        body.collisionFilter.mask = 0;
      } else {
        Body.setVelocity(body, { x: Math.sin(tries + s.w) * 7, y: -2 });
        Body.setAngularVelocity(body, -Math.sin(2 * body.angle) * 0.07);
      }
    }
    Engine.update(engine, STEP);
  }

  const drawn = () => {
    for (const { el, body, w, h } of slips) {
      if (body.plugin.in) {
        el.style.transform = `translate(${body.position.x - w / 2}px, ${body.position.y - h / 2}px) rotate(${body.angle}rad)`;
      }
    }
  };
  const settled = () =>
    slips.every(
      (s) => s.body.plugin.in && !inTheWay(s) && (s.body.isSleeping || s.body.position.y > floor + 60),
    ) && !held;

  let running = false;
  let seen = true;
  let last = 0;
  let left = 0;
  function frame(now: number): void {
    left = Math.min(50, left + now - last);
    last = now;
    for (; left >= STEP; left -= STEP) step();
    drawn();
    let moving = false;
    dips.forEach((d, i) => {
      if (d.step(1 / 60)) moving = true;
      letters[i].style.transform = d.x ? `translateY(${d.x}px)` : '';
    });
    running = seen && (moving || !settled());
    if (running) requestAnimationFrame(frame);
    else if (seen) calm();
  }
  const wake = () => {
    if (running || still || !seen) return;
    running = true;
    last = performance.now();
    requestAnimationFrame(frame);
  };
  const settle = () => {
    for (let i = 0; i < 900; i++) step();
    drawn();
  };

  build();
  if (still) settle();
  else {
    wake();
    whileSeen(hero, (on) => {
      seen = on;
      wake();
    });
  }

  let width = innerWidth;
  let later = 0;
  addEventListener('resize', () => {
    if (innerWidth === width) return;
    width = innerWidth;
    clearTimeout(later);
    later = window.setTimeout(() => {
      build();
      settle();
    }, 160);
  });

  /* The pointer pushes what it passes, and picks up what it presses. */
  let before: { x: number; y: number; t: number } | null = null;
  const place = (e: PointerEvent) => {
    const r = hero.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top, t: performance.now() };
  };
  if (!still) {
    hero.addEventListener('pointermove', (e) => {
      const p = place(e);
      if (held) {
        held.pointA = p;
        wake();
      } else if (before && e.pointerType === 'mouse') {
        const dt = Math.max(8, p.t - before.t);
        const push = { x: ((p.x - before.x) / dt) * 5, y: ((p.y - before.y) / dt) * 5 };
        if (Math.hypot(push.x, push.y) > 1.5) {
          for (const { body, needs, w } of slips) {
            if (needs || !body.plugin.in) continue;
            const dx = body.position.x - p.x;
            const dy = body.position.y - p.y;
            if (Math.abs(dx) > w / 2 + 10 || Math.abs(dy) > 34) continue;
            Sleeping.set(body, false);
            Body.setVelocity(body, {
              x: body.velocity.x * 0.7 + Math.max(-9, Math.min(9, push.x)) * 0.5,
              y: body.velocity.y * 0.7 + Math.max(-11, Math.min(4, push.y)) * 0.5 - 0.8,
            });
            Body.setAngularVelocity(body, body.angularVelocity + (dx / w) * 0.03);
            wake();
          }
        }
      }
      before = p;
    });
    sky.addEventListener('pointerdown', (e) => {
      const slip = slips.find((s) => s.el === (e.target as Element).closest('.slip'));
      if (!slip) return;
      e.preventDefault();
      slip.el.setPointerCapture(e.pointerId);
      const p = place(e);
      const { body } = slip;
      Sleeping.set(body, false);
      const [dx, dy] = [p.x - body.position.x, p.y - body.position.y];
      held = Constraint.create({
        pointA: p,
        bodyB: body,
        pointB: { x: dx, y: dy },
        length: 0,
        stiffness: 0.16,
        damping: 0.12,
      });
      Composite.add(engine.world, held);
      slip.el.dataset.held = '';
      wake();
    });
    const drop = () => {
      if (!held) return;
      Composite.remove(engine.world, held);
      held = null;
      sky.querySelectorAll('[data-held]').forEach((s) => s.removeAttribute('data-held'));
    };
    sky.addEventListener('pointerup', drop);
    sky.addEventListener('pointercancel', drop);
    // What lies there doesn't sleep through a neighbor being taken away.
    sky.addEventListener('pointerup', () => slips.forEach((s) => Sleeping.set(s.body, false)));
  }

  return {
    hop() {
      const next = numbers(Math.floor(time) + 7);
      for (const { body, needs } of slips) {
        if (needs || !body.plugin.in) continue;
        Sleeping.set(body, false);
        Body.setVelocity(body, { x: (next() - 0.5) * 7, y: -5 - next() * 7 });
        Body.setAngularVelocity(body, (next() - 0.5) * 0.12);
      }
      wake();
    },
  };
}
