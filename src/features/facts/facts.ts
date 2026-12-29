import { formatMessageDate } from '../../lib/dates';
import { decodeRfc2047 } from '../../lib/rfc2047';
import type { AiFact, AiSource } from '../ai/ipc';

/** A message or file, with everything a text took from it. */
export interface Origin {
  source: AiSource;
  facts: AiFact[];
}

export function byOrigin(facts: AiFact[]): Origin[] {
  const all: Origin[] = [];
  for (const fact of facts) {
    const same = all.find(
      (o) => o.source.messageId === fact.source.messageId && o.source.file === fact.source.file,
    );
    if (same) same.facts.push(fact);
    else all.push({ source: fact.source, facts: [fact] });
  }
  return all;
}

export const nameOf = (source: AiSource): string =>
  source.file ??
  (decodeRfc2047(source.subject).replace(/^((re|fwd?|aw|sv|wg)\s*:\s*)+/i, '') || '(No subject)');

/** The sentences some facts rest on, each once with everything taken from it. */
export function passagesOf(facts: AiFact[]): { said: string; facts: AiFact[] }[] {
  const said = [...new Set(facts.map((f) => f.said))];
  return said.map((one) => ({ said: one, facts: facts.filter((f) => f.said === one) }));
}

/** For a tooltip: who said it, when, and in which words. */
export const titleOf = (fact: AiFact): string =>
  `${fact.sure ? '' : 'Check this. '}${fact.source.from}, ${formatMessageDate(fact.source.at)}: ${fact.said}`;

/** A text in pieces: what is from other mail, and the rest. */
export function piecesOf(text: string, facts: AiFact[]): (string | { fact: AiFact })[] {
  const pieces: (string | { fact: AiFact })[] = [];
  let at = 0;
  const places = facts
    .map((fact) => ({ fact, from: text.indexOf(fact.text) }))
    .filter((p) => p.from >= 0)
    .sort((a, b) => a.from - b.from);
  for (const { fact, from } of places) {
    if (from < at) continue;
    if (from > at) pieces.push(text.slice(at, from));
    pieces.push({ fact });
    at = from + fact.text.length;
  }
  if (at < text.length) pieces.push(text.slice(at));
  return pieces;
}
