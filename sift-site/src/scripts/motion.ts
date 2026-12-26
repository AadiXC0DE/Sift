export const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
export const wait = (ms: number) => new Promise<void>((done) => setTimeout(done, ms));

/** Once, as soon as it comes into view. Nothing waits: late motion looks broken. */
export function whenSeen(el: Element | null, then: () => void, inside = '0px 0px -12% 0px'): void {
  if (!el) return;
  const seen = new IntersectionObserver(
    (entries) => {
      if (!entries.some((e) => e.isIntersecting)) return;
      seen.disconnect();
      then();
    },
    { rootMargin: inside },
  );
  seen.observe(el);
}

/** Tells whether something is on screen, for what runs all the time. */
export function whileSeen(el: Element, change: (on: boolean) => void): void {
  new IntersectionObserver((entries) => change(entries.at(-1)!.isIntersecting)).observe(el);
}

/** A value that follows another like a weight on a spring. */
export class Spring {
  v = 0;
  constructor(
    public x: number,
    public to = x,
    private stiff = 210,
    private damp = 24,
  ) {}
  /** Says whether it still moves. */
  step(dt: number): boolean {
    this.v += (this.stiff * (this.to - this.x) - this.damp * this.v) * dt;
    this.x += this.v * dt;
    if (Math.abs(this.v) > 0.01 || Math.abs(this.to - this.x) > 0.001) return true;
    this.x = this.to;
    this.v = 0;
    return false;
  }
}

/** Change the page behind a circle that opens from where somebody pressed. */
export function wipe(change: () => void, at?: { clientX: number; clientY: number }): void {
  const start = document.startViewTransition?.bind(document);
  if (!start || still) return change();
  const x = at?.clientX || innerWidth / 2;
  const y = at?.clientY || innerHeight / 2;
  const far = Math.hypot(Math.max(x, innerWidth - x), Math.max(y, innerHeight - y));
  void start(change).ready.then(() =>
    document.documentElement.animate(
      { clipPath: [`circle(0 at ${x}px ${y}px)`, `circle(${far}px at ${x}px ${y}px)`] },
      {
        duration: 620,
        easing: 'cubic-bezier(0.65, 0, 0.2, 1)',
        pseudoElement: '::view-transition-new(root)',
      },
    ),
  );
}
