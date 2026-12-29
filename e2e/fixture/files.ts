/** A stand-in for the Files view: the same rules as `src-tauri/src/files`, over the fixture mailbox. */
import type { FileKind, FilePlace, FilesPage, MailFile } from '../../src/features/files/ipc';
import type { FixtureDb } from './dataset';

const PAGE = 100;
const ENDINGS: [FileKind, RegExp][] = [
  ['pdf', /\.pdf$/i],
  ['picture', /\.(png|jpe?g|gif|webp|heic|svg)$/i],
  ['document', /\.(docx?|odt|rtf|txt|md|pptx?|key|pages)$/i],
  ['sheet', /\.(xlsx?|ods|csv|numbers)$/i],
];
const kindOf = (name: string): FileKind => ENDINGS.find(([, re]) => re.test(name))?.[0] ?? 'other';

const order = (f: FilePlace) => [f.at, f.accountId, f.messageId, f.attachmentId] as const;
const newestFirst = (a: FilePlace, b: FilePlace): number => {
  const [x, y] = [order(a), order(b)];
  const i = x.findIndex((v, n) => v !== y[n]);
  return i < 0 ? 0 : x[i] < y[i] ? 1 : -1;
};

const scan = (f: MailFile, n: number): MailFile => ({
  ...f,
  at: f.at - n * 21_600_000,
  attachmentId: `scan-${n}`,
  name: `scan-${n}.pdf`,
});

const params = new URLSearchParams(window.location.search);
/** `?files=250` adds that many to the first message with a file. */
const extra = Number(params.get('files') ?? 0);
/** `?filesFail=1`: the first time it is asked, the answer is an error. */
let failures = Number(params.get('filesFail') ?? 0);

export function filesCommands(database: () => FixtureDb) {
  return {
    files_list: (args: Record<string, unknown>): FilesPage => {
      if (failures-- > 0) throw { code: 'db', message: 'The mailbox could not be read.', retryable: true };
      const words = String(args.text).toLowerCase().split(/\s+/).filter(Boolean);
      const after = args.after as FilePlace | null;
      const found = database()
        .messages.filter((m) => (args.accountIds as string[]).includes(m.accountId))
        .filter((m) => !m.labelIds.some((l) => l === 'TRASH' || l === 'SPAM' || l === 'DRAFT'))
        .flatMap((m) =>
          m.attachments
            .filter((a) => !a.isInline || !a.mime.startsWith('image/'))
            .map((a): MailFile => ({
              at: m.internalDate,
              accountId: m.accountId,
              messageId: m.id,
              attachmentId: a.id,
              threadId: m.threadId,
              name: a.filename ?? null,
              mime: a.mime,
              size: a.size,
              kind: kindOf(a.filename ?? ''),
              subject: m.subject,
              people: m.isSentByMe ? m.to : [m.from],
              sent: m.isSentByMe,
            })),
        )
        .flatMap((f, i) => (i ? [f] : [f, ...Array.from({ length: extra }, (_, n) => scan(f, n + 1))]))
        .filter((f) => !args.kind || f.kind === args.kind)
        .filter((f) => {
          const all = [f.name, ...f.people.flatMap((p) => [p.n, p.e])].join('\n').toLowerCase();
          return words.every((w) => all.includes(w));
        })
        .sort(newestFirst)
        .filter((f) => !after || newestFirst(f, after) > 0);
      return { files: found.slice(0, PAGE), more: found.length > PAGE };
    },
  };
}
