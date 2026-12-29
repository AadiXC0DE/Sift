const KINDS: [string, RegExp][] = [
  ['pdf', /^pdf$/],
  ['picture', /^(png|jpe?g|gif|webp|hei[cf]|tiff?|bmp|svg|avif)$/],
  ['document', /^(do[ct][xm]?|odt|rtf|txt|md|pages|pp[ts]x?|odp|key|epub)$/],
  ['sheet', /^(xls[xmb]?|ods|csv|tsv|numbers)$/],
];

/** What stands on a file's tile, and its color. The same groups as in `files/mod.rs`. */
export function fileTile(name: string): { kind: string; text: string } {
  const ending = /\.([a-z0-9]{1,8})$/i.exec(name)?.[1].toLowerCase() ?? '';
  const kind = KINDS.find(([, of]) => of.test(ending))?.[0] ?? 'other';
  return { kind, text: /^[a-z0-9]{2,4}$/.test(ending) ? ending.toUpperCase() : '' };
}
