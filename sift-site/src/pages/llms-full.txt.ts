import type { APIRoute } from 'astro';
import changelog from '../../../CHANGELOG.md?raw';
import short from '../../public/llms.txt?raw';
import { apps, CHECKED, rows, sources } from '../lib/compare';
import { faqs } from '../lib/faq';

/** Everything the site says, as plain text, from the same sources as the pages. */
export const GET: APIRoute = () => {
  const latest = changelog
    .split(/^## /m)
    .slice(1, 3)
    .map((v) => `### ${v.trim().replace(/^### /gm, '#### ')}`);
  const text = [
    short.trim(),
    '## Questions',
    ...faqs.map((f) => `### ${f.q}\n\n${f.a}`),
    `## Comparison\n\nFrom each app’s own pages, read on ${CHECKED}.`,
    [
      `| | ${apps.join(' | ')} |`,
      `|${' --- |'.repeat(apps.length + 1)}`,
      ...rows.map((r) => `| ${r.what} | ${r.cells.join(' | ')} |`),
    ].join('\n'),
    ...sources.map((s) => `${s.app}: ${s.links.map(([, href]) => href).join(', ')}`),
    '## Latest changes',
    ...latest,
  ];
  return new Response(`${text.join('\n\n')}\n`, { headers: { 'content-type': 'text/plain; charset=utf-8' } });
};
