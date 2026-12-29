import { Suspense, useEffect, useState } from 'react';
import type { ThreadRow } from '../../app/ipc/types';
import { lazyNow } from '../../lib/lazyNow';

const load = () => import('./RowMenu');
const RowMenu = lazyNow(() => load().then((m) => m.RowMenu));

/** Listens for a right click on the list; the menu itself loads when it is wanted. */
export function RowMenuHost() {
  const [open, setOpen] = useState<{ at: { x: number; y: number }; row: ThreadRow } | null>(null);
  useEffect(() => {
    const look = (e: MouseEvent) => {
      const target = e.target as HTMLElement;
      const option = target.closest?.('[data-testid="list-scroller"] [data-row-key]');
      if (!option) return;
      e.preventDefault();
      // From the keyboard there is no place: under the row then.
      const box = option.getBoundingClientRect();
      const at =
        e.clientX || e.clientY ? { x: e.clientX, y: e.clientY } : { x: box.left + 56, y: box.bottom - 8 };
      void load().then(({ aimAt }) => {
        const row = aimAt(option);
        setOpen(row && { at, row });
      });
    };
    document.addEventListener('contextmenu', look);
    return () => document.removeEventListener('contextmenu', look);
  }, []);
  if (!open) return null;
  return (
    <Suspense fallback={null}>
      <RowMenu key={`${open.at.x}:${open.at.y}`} {...open} onClose={() => setOpen(null)} />
    </Suspense>
  );
}
