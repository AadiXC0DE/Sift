// One row-height token shared by the row renderer, the virtualizer and the
// density-change restore path. Keep the three densities in sync here.
export const ROW_HEIGHTS = {
  compact: 32,
  default: 54,
  comfortable: 66,
} as const;

export type DensityName = keyof typeof ROW_HEIGHTS;

export const DEFAULT_ROW_HEIGHT = ROW_HEIGHTS.default;

/** A preview on a line of its own. */
const PREVIEW_LINE = 20;

/**
 * `lines` is how much of a message shows: 0 only the subject, 1 the preview
 * beside it, 2 the preview below it. A compact row is always one line.
 */
export function rowHeightForDensity(density: string | null | undefined, lines = 1): number {
  const known = density && density in ROW_HEIGHTS ? (density as DensityName) : 'default';
  return ROW_HEIGHTS[known] + (lines > 1 && known !== 'compact' ? PREVIEW_LINE : 0);
}

/**
 * Scroll offset that keeps the same row at the top of the viewport after the
 * density (and therefore the row height) changes. The offset inside the row is
 * scaled so the reading position barely moves.
 */
export function densityScrollTop(
  topIndex: number,
  offsetWithin: number,
  prevHeight: number,
  nextHeight: number,
): number {
  const scaled = prevHeight > 0 ? (offsetWithin * nextHeight) / prevHeight : 0;
  const within = Math.min(Math.max(scaled, 0), Math.max(nextHeight - 1, 0));
  return Math.max(0, topIndex * nextHeight + within);
}
