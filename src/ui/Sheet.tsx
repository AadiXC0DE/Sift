import type { ReactNode } from 'react';

/** A bottom sheet. It closes only on purpose, never by dragging its contents. */
export function Sheet({
  children,
  large = false,
  hidden = false,
}: {
  children: ReactNode;
  large?: boolean;
  /** Out of sight with everything in it kept. */
  hidden?: boolean;
}) {
  return (
    <>
      {!hidden && <div className="sift-sheet-scrim" />}
      <div
        className="sift-sheet"
        data-large={large || undefined}
        style={hidden ? { display: 'none' } : undefined}
      >
        {children}
      </div>
    </>
  );
}
