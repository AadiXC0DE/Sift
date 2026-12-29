import { Suspense, useEffect, useState } from 'react';
import type { ThreadRow } from '../../app/ipc/types';
import type { TargetGroup } from './listCommands';
import { onIdle } from '../../lib/idle';
import { lazyNow } from '../../lib/lazyNow';

const load = () => import('./RowMenu');
const RowMenu = lazyNow(() => load().then((m) => m.RowMenu));

/** Listens for a right click on the list; the menu itself loads when it is wanted. */
export function RowMenuHost() {
  const [open, setOpen] = useState<{
    at: { x: number; y: number };
    row: ThreadRow;
    targets: TargetGroup[];
  } | null>(null);
  useEffect(() => {
    const look = (e: MouseEvent) => {
      const target = e.target as HTMLElement;
      const list = target.closest?.('[data-testid="list-scroller"]');
      // The menu key goes to the list itself, which has the focus for its rows.
      const active = target.getAttribute?.('aria-activedescendant');
      const byKey = list && active ? document.getElementById(active) : null;
      const option = byKey ?? (list && target.closest('[data-row-key]'));
      if (!option) return;
      e.preventDefault();
      // From the keyboard there is no place: under the row then.
      const box = option.getBoundingClientRect();
      const at =
        !byKey && (e.clientX || e.clientY)
          ? { x: e.clientX, y: e.clientY }
          : { x: box.left + 56, y: box.bottom - 8 };
      void load().then(({ aimAt }) => {
        const aim = aimAt(option);
        setOpen(aim && { at, ...aim });
      });
    };
    document.addEventListener('contextmenu', look);
    // The first right click must not wait for it either.
    const cancel = onIdle(RowMenu.preload);
    return () => {
      cancel();
      document.removeEventListener('contextmenu', look);
    };
  }, []);
  if (!open) return null;
  return (
    <Suspense fallback={null}>
      <RowMenu key={`${open.at.x}:${open.at.y}`} {...open} onClose={() => setOpen(null)} />
    </Suspense>
  );
}
