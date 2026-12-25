/** Shapes for the plain text a model writes. Nothing here produces markup. */

export type Piece = string | { cite: number[] };

export interface AnswerLine {
  kind: 'text' | 'item' | 'ask';
  pieces: Piece[];
}

/**
 * Split an answer into lines. `- ` marks a list item and `* ` something that
 * is waiting for the user. `[2]` and `[2, 3]` become citations.
 */
export function readAnswer(text: string): AnswerLine[] {
  return text
    .split('\n')
    .map((line) => line.trim())
    .filter(Boolean)
    .map((line) => {
      const marked = /^([-*•])\s+(.*)$/.exec(line);
      const kind = !marked ? 'text' : marked[1] === '*' ? 'ask' : 'item';
      return { kind, pieces: readPieces(marked ? marked[2] : line) };
    });
}

function readPieces(line: string): Piece[] {
  const pieces: Piece[] = [];
  let at = 0;
  for (const match of line.matchAll(/\s*\[(\d+(?:\s*,\s*\d+)*)\]/g)) {
    if (match.index > at) pieces.push(line.slice(at, match.index));
    const cite = match[1].split(',').map(Number);
    const last = pieces.at(-1);
    if (typeof last === 'object') last.cite.push(...cite);
    else pieces.push({ cite });
    at = match.index + match[0].length;
  }
  // The start of a citation that is still being written.
  const rest = line.slice(at).replace(/\s*\[[\d,\s]*$/, '');
  if (rest) pieces.push(rest);
  return pieces;
}

/** What was searched, as a person would say it: words and phrases, each once. */
export function describeSearches(searches: string[]): string {
  const terms = searches
    .flatMap((s) => s.split(/\s+OR\s+/))
    .map((s) => s.replace(/"/g, '').trim().toLowerCase())
    .filter(Boolean);
  const unique = [...new Set(terms)];
  const shown = unique.slice(0, 5).join(', ');
  return unique.length > 5 ? `${shown} and ${unique.length - 5} more` : shown;
}

/** How much is being read: “12 messages and 1 file”. */
export function describeSources(sources: { file?: string }[]): string {
  const count = (n: number, what: string) => `${n} ${what}${n === 1 ? '' : 's'}`;
  const files = sources.filter((s) => s.file).length;
  const messages = count(sources.length - files, 'message');
  return files ? `${messages} and ${count(files, 'file')}` : messages;
}

/** `[date]`: something only the user can fill in. */
export function findPlaceholders(text: string): string[] {
  return [...new Set(text.match(/\[[^\][\n]{1,60}\]/g) ?? [])];
}
