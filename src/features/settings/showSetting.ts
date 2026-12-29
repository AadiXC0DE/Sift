const EVERY_MS = 60;
const TRIES = 20;
const SHOWN_MS = 1600;

function lookFor(page: HTMLElement, name: string): HTMLElement | null {
  for (const el of page.querySelectorAll<HTMLElement>('span, h3, label, button, [role="group"]')) {
    const text = el.getAttribute('aria-label') ?? el.textContent ?? '';
    if (!text.trim().startsWith(name)) continue;
    const row = el.closest<HTMLElement>('.sift-setting, .sift-shortcut-row');
    return row ?? (el.tagName === 'SPAN' ? el.parentElement : el);
  }
  return null;
}

/**
 * Bring one setting into view and mark it for a moment. Some pages fill in
 * after they open, so it is looked for a little while. Returns how to stop.
 */
export function showSetting(page: HTMLElement, name: string): () => void {
  let tries = 0;
  let marked: HTMLElement | null = null;
  let timer = setTimeout(look, 0);
  function look() {
    marked = lookFor(page, name);
    if (!marked) {
      if (++tries < TRIES) timer = setTimeout(look, EVERY_MS);
      return;
    }
    marked.scrollIntoView({ block: 'center' });
    marked.dataset.found = 'true';
    const control = marked.matches('button')
      ? marked
      : marked.querySelector<HTMLElement>('button:not(:disabled), input, select');
    control?.focus({ preventScroll: true });
    timer = setTimeout(done, SHOWN_MS);
  }
  function done() {
    clearTimeout(timer);
    if (marked) delete marked.dataset.found;
  }
  return done;
}
