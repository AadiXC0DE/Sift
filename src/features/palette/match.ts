/** A piece of a name, and whether the query is why it is in the list. */
export interface Piece {
  text: string;
  hit: boolean;
}

/** Where `query` is in `name`: whole, best at the start of a word, or else letter by letter. */
export function matchPieces(name: string, query: string): Piece[] {
  const q = query.toLowerCase();
  const low = name.toLowerCase();
  // Some letters change their length in lower case; the places would be wrong then.
  if (!q || low.length !== name.length) return [{ text: name, hit: false }];
  const hits = new Set<number>();
  const atWord = low.startsWith(q) ? 0 : low.indexOf(` ${q}`) + 1;
  const at = low.startsWith(q) || atWord > 0 ? atWord : low.indexOf(q);
  if (at >= 0) for (let i = 0; i < q.length; i++) hits.add(at + i);
  else {
    let next = 0;
    for (let i = 0; i < low.length && next < q.length; i++) {
      if (low[i] !== q[next]) continue;
      hits.add(i);
      next++;
    }
    if (next < q.length) return [{ text: name, hit: false }];
  }
  const pieces: Piece[] = [];
  for (let i = 0; i < name.length; i++) {
    const hit = hits.has(i);
    const last = pieces[pieces.length - 1];
    if (last?.hit === hit) last.text += name[i];
    else pieces.push({ text: name[i], hit });
  }
  return pieces;
}
