export const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
export const wait = (ms: number) => new Promise<void>((done) => setTimeout(done, ms));

/** Once, when most of it can be seen. */
export function whenSeen(el: Element | null, then: () => void, part = 0.6): void {
  if (!el) return;
  const seen = new IntersectionObserver(
    (entries) => {
      if (!entries.some((e) => e.isIntersecting)) return;
      seen.disconnect();
      then();
    },
    { threshold: part },
  );
  seen.observe(el);
}
