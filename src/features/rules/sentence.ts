/** A rule as the form shows it, and as one sentence. */
import type {
  MailRule,
  MailRuleInput,
  RuleAction,
  RuleActionKind,
  RuleCondition,
  RuleField,
  RuleOp,
} from '../mail-utilities/ipc';
import type { RuleIdea } from '../ai/ipc';

/** What a line under “When mail arrives” can be. One phrase says what is looked at and how. */
export interface When {
  field: RuleField;
  op: RuleOp;
  phrase: string;
  /** What could stand there. */
  hint?: string;
}

export const WHEN: When[] = [
  { field: 'sender', op: 'domain', phrase: 'from anybody at', hint: 'acme.com' },
  { field: 'sender', op: 'is', phrase: 'from the address', hint: 'ada@acme.com' },
  { field: 'sender', op: 'contains', phrase: 'from an address with', hint: 'billing' },
  { field: 'recipient', op: 'is', phrase: 'sent to the address', hint: 'team@acme.com' },
  { field: 'recipient', op: 'domain', phrase: 'sent to anybody at', hint: 'acme.com' },
  { field: 'recipient', op: 'contains', phrase: 'sent to an address with', hint: '+shop' },
  { field: 'subject', op: 'contains', phrase: 'with a subject that has', hint: 'invoice' },
  { field: 'hasAttachment', op: 'isTrue', phrase: 'with a file attached' },
];
/** The condition in words. It always comes last, and is always asked for as well. */
export const ABOUT_PHRASE = 'about';
export const ABOUT_HINT = 'a client who asks for an invoice';

const whenOf = (c: Pick<RuleCondition, 'field' | 'op'>): When =>
  WHEN.find((w) => w.field === c.field && w.op === c.op) ?? WHEN[0];
export const whenKey = (c: Pick<RuleCondition, 'field' | 'op'>): string => `${c.field}/${c.op}`;

/** What a line under “Then” can be, as the form and as a finished sentence say it. */
export const THEN: { kind: RuleActionKind; phrase: string }[] = [
  { kind: 'addLabel', phrase: 'add the label' },
  { kind: 'draftReply', phrase: 'have a reply ready that says' },
  { kind: 'star', phrase: 'star it' },
  { kind: 'markRead', phrase: 'mark it as read' },
  { kind: 'archive', phrase: 'archive it' },
  { kind: 'snooze', phrase: 'snooze it until' },
  { kind: 'remind', phrase: 'remind me if no answer in' },
  { kind: 'notify', phrase: 'tell me' },
  { kind: 'junk', phrase: 'move it to Junk' },
];

/** The days a rule can snooze until. It is written once, so it names no date. */
export const UNTIL: Record<string, string> = {
  evening: 'this evening',
  tomorrow: 'tomorrow morning',
  monday: 'Monday morning',
  tuesday: 'Tuesday morning',
  wednesday: 'Wednesday morning',
  thursday: 'Thursday morning',
  friday: 'Friday morning',
  saturday: 'Saturday morning',
  sunday: 'Sunday morning',
};
export const REMIND_DAYS = { least: 1, most: 60 };

export interface WhenLine extends RuleCondition {
  key: string;
}
export interface ThenLine {
  key: string;
  kind: RuleActionKind;
  labelId: string | null;
  /** A label that is made when the rule is saved. */
  newLabel: string | null;
  value: string;
}

/** What the form holds. */
export interface Draft {
  accountId: string;
  /** `null` for a new one. */
  id: string | null;
  revision: number | null;
  sortOrder: number | null;
  enabled: boolean;
  name: string;
  match: 'all' | 'any';
  when: WhenLine[];
  /** What it is about, or `null` without that line. */
  about: string | null;
  then: ThenLine[];
}

const key = (): string => crypto.randomUUID();
export const whenLine = (field: RuleField, op: RuleOp, value = ''): WhenLine => ({
  key: key(),
  field,
  op,
  value,
});
export const thenLine = (kind: RuleActionKind, value = VALUES[kind] ?? ''): ThenLine => ({
  key: key(),
  kind,
  labelId: null,
  newLabel: null,
  value,
});
/** What a new line begins with. */
const VALUES: Partial<Record<RuleActionKind, string>> = { snooze: 'tomorrow', remind: '3' };

export const emptyDraft = (accountId: string): Draft => ({
  accountId,
  id: null,
  revision: null,
  sortOrder: null,
  enabled: false,
  name: '',
  match: 'all',
  when: [whenLine('sender', 'domain')],
  about: null,
  then: [thenLine('addLabel')],
});

export function draftOf(rule: MailRule): Draft {
  return {
    accountId: rule.accountId,
    id: rule.id,
    revision: rule.revision,
    sortOrder: rule.sortOrder,
    enabled: rule.enabled,
    name: rule.name,
    match: rule.match,
    when: rule.conditions.filter((c) => c.field !== 'about').map((c) => ({ ...c, key: key() })),
    about: rule.conditions.find((c) => c.field === 'about')?.value ?? null,
    then: rule.actions.map((a) => ({ ...thenLine(a.kind, a.value ?? ''), labelId: a.labelId ?? null })),
  };
}

/** Fill in the form from a sentence. `labels` are those of the account. */
export function draftFrom(accountId: string, idea: RuleIdea, labels: { id: string; name: string }[]): Draft {
  const labelled = (name: string) => {
    const known = labels.find((l) => l.name.toLowerCase() === name.toLowerCase());
    return known ? { labelId: known.id } : { newLabel: name };
  };
  return {
    ...emptyDraft(accountId),
    name: idea.name,
    match: idea.match,
    when: idea.conditions
      .filter((c) => c.field !== 'about')
      .map((c) => ({ ...c, value: c.value.trim(), key: key() })),
    about: idea.conditions.find((c) => c.field === 'about')?.value ?? null,
    then: idea.actions.map((a) => ({
      ...thenLine(a.kind, a.value),
      ...(a.kind === 'addLabel' ? labelled(a.label) : {}),
    })),
  };
}

/** The same rule for another account, whose labels have other ids. */
export function moveTo(
  draft: Draft,
  accountId: string,
  nameOf: (labelId: string) => string | undefined,
  labels: { id: string; name: string }[],
): Draft {
  return {
    ...draft,
    accountId,
    then: draft.then.map((t) => {
      const name = t.newLabel ?? (t.labelId && nameOf(t.labelId));
      if (t.kind !== 'addLabel' || !name) return t;
      const same = labels.find((l) => l.name.toLowerCase() === name.toLowerCase());
      return { ...t, labelId: same?.id ?? null, newLabel: same ? null : name };
    }),
  };
}

/** What was typed as it can match: “@Acme.com” is a domain, “billing” only part of an address. */
export function tidy(line: WhenLine): WhenLine {
  const value = line.value.trim();
  if (!value || (line.op !== 'domain' && line.op !== 'is')) return { ...line, value };
  const address = value.replace(/^mailto:/i, '');
  if (!/[@.]/.test(address)) return { ...line, op: 'contains', value: address };
  const [name, domain] = address.includes('@') ? address.split('@') : ['', address];
  if (name) return { ...line, op: 'is', value: address };
  return { ...line, op: 'domain', value: domain ?? '' };
}

/** A stored rule as it is sent back, so that nothing the user didn’t touch changes. */
export const storedInput = (r: MailRule): MailRuleInput => ({
  id: r.id,
  accountId: r.accountId,
  name: r.name,
  enabled: r.enabled,
  match: r.match,
  conditions: r.conditions,
  actions: r.actions,
  sortOrder: r.sortOrder,
});

/** The rule to store. A new label has no id yet, so that is for the caller. */
export function inputOf(draft: Draft): MailRuleInput {
  const when = draft.when.map((line) => {
    const { field, op, value } = tidy(line);
    return { field, op, value: op === 'isTrue' ? '' : value };
  });
  const about = draft.about?.replace(/\s+/g, ' ').trim();
  if (about) when.push({ field: 'about', op: 'means', value: about });
  return {
    id: draft.id,
    accountId: draft.accountId,
    name: draft.name.trim() || suggestName(draft),
    enabled: draft.enabled,
    match: draft.match,
    conditions: when,
    actions: draft.then.map((t) => {
      const action: RuleAction = { kind: t.kind, labelId: t.kind === 'addLabel' ? t.labelId : null };
      return t.value.trim() ? { ...action, value: t.value.trim() } : action;
    }),
    sortOrder: draft.sortOrder ?? undefined,
  };
}

/** What is still missing before it can be tried or saved, in one sentence. */
export function missing(draft: Draft): string | null {
  return missingWhen(draft) ?? missingThen(draft);
}

export function missingWhen({ when, about }: Draft): string | null {
  if (!when.length && about === null) return 'Say which mail it is about.';
  if (when.some((c) => c.op !== 'isTrue' && !c.value.trim())) return 'Fill in the empty line above.';
  if (about !== null && !about.trim()) return 'Say in a few words what it is about.';
  return null;
}

function missingThen({ then }: Draft): string | null {
  if (!then.length) return 'Say what should happen.';
  const has = (kind: RuleActionKind) => then.some((t) => t.kind === kind);
  if (then.some((t) => t.kind === 'addLabel' && !t.labelId && !t.newLabel?.trim())) return 'Choose a label.';
  if (then.some((t) => t.kind === 'draftReply' && !t.value.trim())) return 'Say what the reply should say.';
  const days = then.find((t) => t.kind === 'remind')?.value;
  if (days !== undefined && !(Number(days) >= REMIND_DAYS.least && Number(days) <= REMIND_DAYS.most))
    return `Sift can remind you after ${REMIND_DAYS.least} to ${REMIND_DAYS.most} days.`;
  if (has('snooze') && (has('archive') || has('junk')))
    return 'Snooze brings the mail back. Leave out the action that puts it away.';
  return null;
}

/** Whether somebody has to read mail for it. */
export const needsAi = (rule: { conditions: RuleCondition[]; actions: RuleAction[] }): boolean =>
  rule.conditions.some((c) => c.field === 'about') || rule.actions.some((a) => a.kind === 'draftReply');

const list = (parts: string[], word: string): string =>
  parts.length > 1 ? `${parts.slice(0, -1).join(', ')} ${word} ${parts.at(-1)}` : (parts[0] ?? '');
const capital = (text: string): string => text.charAt(0).toUpperCase() + text.slice(1);

/** “From anybody at acme.com”, “With a file attached and about …”. */
export function describeWhen(rule: Pick<MailRule, 'conditions' | 'match'>): string {
  const exact = rule.conditions.filter((c) => c.field !== 'about');
  const parts = exact.map((c) =>
    c.op === 'isTrue'
      ? whenOf(c).phrase
      : `${whenOf(c).phrase} ${c.field === 'subject' || c.op === 'contains' ? `“${c.value}”` : c.value}`,
  );
  const about = rule.conditions.find((c) => c.field === 'about');
  const said = list(parts, rule.match === 'any' ? 'or' : 'and');
  return capital(
    about ? `${said}${said ? (parts.length > 1 ? ', and ' : ' and ') : ''}about ${about.value}` : said,
  );
}

/** “add the label Invoices and archive it”. */
export function describeThen(actions: RuleAction[], labelName: (id: string) => string | undefined): string {
  const said = actions.map((a) => {
    const phrase = THEN.find((t) => t.kind === a.kind)?.phrase ?? a.kind;
    switch (a.kind) {
      case 'addLabel':
        return `${phrase} ${(a.labelId && labelName(a.labelId)) || '(none)'}`;
      case 'draftReply':
        return `${phrase} “${a.value}”`;
      case 'snooze':
        return `${phrase} ${UNTIL[a.value ?? ''] ?? a.value}`;
      case 'remind':
        return `${phrase} ${a.value} ${a.value === '1' ? 'day' : 'days'}`;
      default:
        return phrase;
    }
  });
  return list(said, 'and');
}

/** A name for a rule nobody gave one. Empty as long as nothing says what it is about. */
export function suggestName(draft: Draft): string {
  const short = (text: string) =>
    capital(text.length > 40 ? `${text.slice(0, 40).replace(/\s+\S*$/, '')}…` : text);
  const about = draft.about?.replace(/\s+/g, ' ').trim();
  if (about) return short(about);
  const first = draft.when.map(tidy).find((c) => c.value || c.op === 'isTrue');
  switch (first?.field) {
    case 'sender':
      return short(`from ${first.value}`);
    case 'recipient':
      return short(`sent to ${first.value}`);
    case 'subject':
      return short(first.value);
    case 'hasAttachment':
      return 'Mail with a file';
    default:
      return '';
  }
}
