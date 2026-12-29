const KINDS: [string, RegExp][] = [
  ['pdf', /^pdf$/],
  ['picture', /^(png|jpe?g|gif|webp|hei[cf]|tiff?|bmp|svg|avif)$/],
  ['document', /^(do[ct][xm]?|odt|rtf|txt|md|pages|pp[ts]x?|odp|key|epub)$/],
  ['sheet', /^(xls[xmb]?|ods|csv|tsv|numbers)$/],
];

const TURNS = /[\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/g;

/**
 * A file's name without the hidden marks that turn text around, which make
 * "invoice[mark]fdp.exe" look like "invoiceexe.pdf". It is saved like this too.
 */
export const plainName = (name: string): string => name.replace(TURNS, '');

/** What stands on a file's tile, and its color. The same groups as in `files/mod.rs`. */
export function fileTile(name: string): { kind: string; text: string } {
  const ending = /\.([a-z0-9]{1,8})$/i.exec(name)?.[1].toLowerCase() ?? '';
  const kind = KINDS.find(([, of]) => of.test(ending))?.[0] ?? 'other';
  return { kind, text: /^[a-z0-9]{2,4}$/.test(ending) ? ending.toUpperCase() : '' };
}
