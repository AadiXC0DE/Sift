import type { ReactNode } from 'react';

/** A bottom sheet. It closes only on purpose, never by dragging its contents. */
export function Sheet({ children }: { children: ReactNode }) {
  return (
    <>
      <div className="sift-sheet-scrim" />
      <div className="sift-sheet">{children}</div>
    </>
  );
}
