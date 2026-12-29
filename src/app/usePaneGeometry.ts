import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { PaneLayout } from '../stores/viewStore';
import {
  DEFAULT_PANE_SIZES,
  LIST_MAX_W,
  LIST_MIN_H,
  READER_MIN_H,
  READER_MIN_W,
  clampListHeight,
  clampListWidth,
  panesFitSideBySide,
  panesFitStacked,
  readPaneSizes,
  writePaneSizes,
} from './paneSize';

type Axis = 'x' | 'y';

/**
 * Sizes of the list and reader. The row holding both is measured, not the
 * window, so the sidebar is already accounted for. When the panes do not fit,
 * the layout falls back to "off" without changing the user's preference.
 */
export function usePaneGeometry(preferred: PaneLayout) {
  const rowRef = useRef<HTMLDivElement>(null);
  const [box, setBox] = useState({ w: 0, h: 0 });
  const [sizes, setSizes] = useState(readPaneSizes);
  const latest = useRef(sizes);
  latest.current = sizes;
  const [dragAxis, setDragAxis] = useState<Axis | null>(null);
  const origin = useRef({ pointer: 0, size: 0 });

  // Measured before the first paint: in a narrow window the list would start
  // too wide and jump once the observer reports.
  useLayoutEffect(() => {
    const el = rowRef.current;
    if (!el) return;
    setBox({ w: el.clientWidth, h: el.clientHeight });
    const observer = new ResizeObserver((entries) => {
      const rect = entries[0]?.contentRect;
      if (rect) setBox({ w: Math.round(rect.width), h: Math.round(rect.height) });
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const resized = (s: typeof sizes, axis: Axis, size: number) =>
    axis === 'x'
      ? { ...s, listWidth: clampListWidth(size, box.w) }
      : { ...s, listHeight: clampListHeight(size, box.h) };

  useEffect(() => {
    if (!dragAxis) return;
    const move = (e: PointerEvent) => {
      const at = dragAxis === 'x' ? e.clientX : e.clientY;
      setSizes((s) => resized(s, dragAxis, origin.current.size + at - origin.current.pointer));
    };
    const finish = () => {
      setDragAxis(null);
      writePaneSizes(latest.current);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', finish, { once: true });
    window.addEventListener('pointercancel', finish, { once: true });
    return () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', finish);
      window.removeEventListener('pointercancel', finish);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [dragAxis, box.w, box.h]);

  // Before the first measurement the stored layout is trusted, so launch does
  // not flash the wrong one.
  const measured = box.w > 0 && box.h > 0;
  const fits = !measured || (preferred === 'bottom' ? panesFitStacked(box.h) : panesFitSideBySide(box.w));
  const layout: PaneLayout = preferred !== 'off' && !fits ? 'off' : preferred;
  const axis: Axis = layout === 'bottom' ? 'y' : 'x';

  return {
    rowRef,
    box,
    layout,
    listWidth: clampListWidth(sizes.listWidth, box.w || LIST_MAX_W + READER_MIN_W),
    listHeight: clampListHeight(sizes.listHeight, box.h || LIST_MIN_H + READER_MIN_H),
    beginResize: (e: React.PointerEvent) => {
      e.preventDefault();
      origin.current =
        axis === 'x'
          ? { pointer: e.clientX, size: sizes.listWidth }
          : { pointer: e.clientY, size: sizes.listHeight };
      setDragAxis(axis);
    },
    nudge: (delta: number) =>
      setSizes((s) => {
        const next = resized(s, axis, (axis === 'x' ? s.listWidth : s.listHeight) + delta);
        writePaneSizes(next);
        return next;
      }),
    reset: () => {
      setSizes({ ...DEFAULT_PANE_SIZES });
      writePaneSizes(DEFAULT_PANE_SIZES);
    },
  };
}
