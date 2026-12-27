/** Plain-text composition helpers (P5.5 plain-text toggle). */

/** Convert pasted HTML to readable text without executing or keeping markup. */
export function htmlToPlainText(html: string): string {
  const doc = new DOMParser().parseFromString(html, 'text/html');
  return doc.body.textContent ?? '';
}

/** Escape text so it survives an HTML paste pipeline as literal characters. */
export function escapeHtml(text: string): string {
  return text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

/** What the user wrote in a message: not the signature, nor what it quotes. */
export function ownWords(html: string): string {
  const doc = new DOMParser().parseFromString(html, 'text/html');
  const notOwn = '[data-sift-signature],[data-sift-quote],[data-sift-forward],.sift-quote,.gmail_quote';
  for (const part of doc.querySelectorAll(notOwn)) part.remove();
  for (const block of doc.querySelectorAll('p,div,li,br')) block.append(' ');
  return (doc.body.textContent ?? '').replace(/\s+/g, ' ').trim();
}
