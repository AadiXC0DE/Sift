/**
 * The colors a message was made with, as Gmail shows them.
 *
 * Many newsletters carry a second set for dark mode, in a media query. Gmail
 * ignores it, so nobody notices when it is only half done. In a frame of a dark
 * app the query is true while the message still lies on white, which leaves
 * light text on a light page. So the question always has the same answer: light.
 */
const NEVER = '(max-width: 0px)';
const ALWAYS = '(min-width: 0px)';
const QUERY = /\(\s*prefers-color-scheme\s*(?::\s*(dark|light)\s*)?\)/gi;

const answer = (css: string): string =>
  css.replace(QUERY, (_, mode?: string) => (mode?.toLowerCase() === 'dark' ? NEVER : ALWAYS));

export function lightOnly(html: string): string {
  if (!/prefers-color-scheme/i.test(html)) return html;
  return (
    html
      .replace(/<style\b[^>]*>[\s\S]*?<\/style\s*>/gi, answer)
      // A picture for dark mode, or a stylesheet that is only for it.
      .replace(/\bmedia\s*=\s*("[^"]*"|'[^']*')/gi, answer)
  );
}

const BODY = /^<style data-body="([^"]*)" data-body-id="([^"]*)"><\/style>/;

/** The class and the id of the message's own page, which its styles may be about. */
export function bodyNames(html: string): { classes: string; id: string } {
  const [, classes = '', id = ''] = BODY.exec(html) ?? [];
  const safe = (s: string) => s.replace(/[^\w\s-]/g, '');
  return {
    classes: safe(classes)
      .split(/\s+/)
      .filter((c) => c && !c.startsWith('sift-'))
      .join(' '),
    id: safe(id).trim(),
  };
}
