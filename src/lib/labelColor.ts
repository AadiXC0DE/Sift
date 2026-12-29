import type { Label } from '../app/ipc/types';

/** The colors a label can have; `styles/labels.css` holds them for light and dark. */
export const LABEL_COLORS = ['blue', 'cyan', 'teal', 'green', 'violet', 'plum', 'rose', 'slate'] as const;
export type LabelColor = (typeof LABEL_COLORS)[number];

type Named = Pick<Label, 'account_id' | 'name'> & Partial<Pick<Label, 'color_bg'>>;
/** What the user chose, by `colorKey`. */
export type ChosenColors = Record<string, string>;

export const colorKey = (label: Named): string => `${label.account_id}:${label.name}`;

/** The nearest of ours to a color of Gmail's. */
function nearest(hex: string): LabelColor | null {
  const m = /^#([\da-f]{2})([\da-f]{2})([\da-f]{2})$/i.exec(hex);
  if (!m) return null;
  const [r, g, b] = m.slice(1).map((c) => parseInt(c, 16));
  const max = Math.max(r, g, b);
  const range = max - Math.min(r, g, b);
  if (range < 24) return 'slate';
  const sixth = max === r ? (g - b) / range : max === g ? 2 + (b - r) / range : 4 + (r - g) / range;
  const hue = (sixth * 60 + 360) % 360;
  if (hue < 45) return 'rose';
  if (hue < 155) return 'green';
  if (hue < 180) return 'teal';
  if (hue < 205) return 'cyan';
  if (hue < 245) return 'blue';
  if (hue < 285) return 'violet';
  return hue < 330 ? 'plum' : 'rose';
}

/** The chosen color, else Gmail's, else one that follows from the name and so never changes. */
export function labelColor(label: Named, chosen: ChosenColors = {}): LabelColor {
  const own = chosen[colorKey(label)] as LabelColor;
  if (LABEL_COLORS.includes(own)) return own;
  const gmail = label.color_bg && nearest(label.color_bg);
  if (gmail) return gmail;
  let hash = 42;
  for (const c of label.name) hash = (hash * 31 + c.codePointAt(0)!) >>> 0;
  // Grey is for who chooses it.
  return LABEL_COLORS[hash % (LABEL_COLORS.length - 1)];
}

/** For a label's name. */
export const labelInk = (color: LabelColor): string => `var(--label-${color})`;
/** For an icon or a dot. */
export const labelMark = (color: LabelColor): string => `var(--mark-${color})`;
