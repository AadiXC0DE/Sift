import { COLOR_MIX_SUPPORTED } from '../lib/css';

// P9.5 — the tint below is color-mix(); see lib/css.ts for why this is a
// runtime check rather than a CSS fallback. The neutral surface keeps the chip
// readable on both themes when the engine cannot mix. More than this and the
// name is too pale to read on the highlighted row of a list.
export function Chip({
  label,
  color = 'var(--accent)',
  leaf = false,
  tint = 8,
}: {
  label: string;
  color?: string;
  /** Only the last part of a nested label; the whole name is in the tooltip. */
  leaf?: boolean;
  /** Percent of the color behind the name. */
  tint?: number;
}) {
  return (
    <span
      title={label}
      style={{
        height: 20,
        fontSize: 11.5,
        borderRadius: 5,
        padding: '0 7px',
        display: 'inline-flex',
        alignItems: 'center',
        background: COLOR_MIX_SUPPORTED ? `color-mix(in oklab, ${color} ${tint}%, transparent)` : 'var(--n2)',
        color: color === 'var(--accent)' ? 'var(--accent-text)' : color,
        whiteSpace: 'nowrap',
        overflow: 'hidden',
        maxWidth: 140,
      }}
    >
      {leaf ? label.split('/').at(-1) : label}
    </span>
  );
}
