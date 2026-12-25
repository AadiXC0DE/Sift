import React from 'react';
import { DIVIDER_SIZE, LIST_MIN_H, LIST_MIN_W, READER_MIN_H, READER_MIN_W } from './paneSize';
import type { usePaneGeometry } from './usePaneGeometry';

/** The resize handle: pointer drag, arrow keys, double-click to reset. */
export function PaneDivider({ panes }: { panes: ReturnType<typeof usePaneGeometry> }) {
  const stacked = panes.layout === 'bottom';
  const min = stacked ? LIST_MIN_H : LIST_MIN_W;
  const available = stacked ? panes.box.h - READER_MIN_H : panes.box.w - READER_MIN_W;
  return (
    <div
      role="separator"
      tabIndex={0}
      aria-orientation={stacked ? 'horizontal' : 'vertical'}
      aria-label={stacked ? 'Resize message list' : 'Resize reading pane'}
      aria-valuemin={min}
      aria-valuemax={Math.max(min, available)}
      aria-valuenow={stacked ? panes.listHeight : panes.listWidth}
      data-testid="pane-divider"
      className="sift-divider"
      onPointerDown={panes.beginResize}
      onDoubleClick={panes.reset}
      onKeyDown={(e) => {
        const [less, more] = stacked ? ['ArrowUp', 'ArrowDown'] : ['ArrowLeft', 'ArrowRight'];
        if (e.key !== less && e.key !== more) return;
        e.preventDefault();
        panes.nudge(e.key === more ? 16 : -16);
      }}
      style={{
        flex: `0 0 ${DIVIDER_SIZE}px`,
        cursor: stacked ? 'row-resize' : 'col-resize',
        touchAction: 'none',
        zIndex: 3,
      }}
    />
  );
}
