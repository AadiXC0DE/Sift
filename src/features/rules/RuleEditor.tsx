import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { ChevronDown, Plus, X } from 'lucide-react';
import { api } from '../../app/ipc/commands';
import type { Label } from '../../app/ipc/types';
import { readSiftError } from '../../lib/siftError';
import { Button } from '../../ui/Button';
import { IconButton } from '../../ui/IconButton';
import { aiName, useAi } from '../ai/aiStore';
import { ConnectFirst } from '../ai/ConnectFirst';
import type { RuleActionKind } from '../mail-utilities/ipc';
import { ruleCalls } from './ipc';
import {
  ABOUT_HINT,
  ABOUT_PHRASE,
  inputOf,
  missing,
  missingWhen,
  moveTo,
  REMIND_DAYS,
  suggestName,
  THEN,
  thenLine,
  tidy,
  UNTIL,
  WHEN,
  whenKey,
  whenLine,
  type Draft,
  type ThenLine,
  type WhenLine,
} from './sentence';
import { TryRule, useRuleTrial } from './RuleTrial';

/**
 * A rule as a sentence: When mail arrives from … and about …, then … and ….
 * Every line is a phrase and what belongs to it, so it can be read aloud.
 */
export function RuleEditor({
  initial,
  accounts,
  labels,
  onDone,
  onDelete,
}: {
  initial: Draft;
  accounts: { id: string; name: string }[];
  labels: Record<string, Label[]>;
  /** `true` when something was saved. */
  onDone: (saved: boolean) => void;
  onDelete?: () => void;
}) {
  const [draft, setDraft] = useState(initial);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const trial = useRuleTrial();
  const provider = useAi((s) => s.status?.provider ?? null);
  const excluded = useAi((s) => s.status?.excludedAccounts.includes(draft.accountId) ?? false);

  const form = useRef<HTMLFormElement>(null);
  useEffect(() => {
    // The list it was opened from is gone, and the focus with it.
    const first = initial.id ? null : form.current?.querySelector<HTMLElement>('input, textarea');
    (first ?? form.current)?.focus();
  }, [initial.id]);

  const own = (labels[draft.accountId] ?? []).filter((l) => l.kind === 'user');
  const { when, about, then } = draft;
  const inWords = about !== null;
  const ai = inWords || then.some((t) => t.kind === 'draftReply');
  // A rule that is there already can be renamed or turned off without an AI.
  const blocked = ai && (!provider || excluded);

  /** The rule is another one now, so what a trial said is about the old one. */
  const change = (next: Partial<Draft>, sameMail = false) => {
    setError(null);
    if (!sameMail) trial.outdate();
    setDraft((d) => ({ ...d, ...next }));
  };
  const setWhen = (key: string, next: WhenLine) =>
    change({ when: when.map((line) => (line.key === key ? next : line)) });
  const setThen = (key: string, next: ThenLine) =>
    change({ then: then.map((line) => (line.key === key ? next : line)) }, true);

  /** The empty line a new rule begins with isn’t meant to stay. */
  const sayAbout = () => change({ about: '', when: when.filter((l) => l.op === 'isTrue' || l.value.trim()) });

  const save = async (enabled: boolean) => {
    const wrong = missing(draft);
    if (wrong) return setError(wrong);
    setSaving(true);
    try {
      const lines = await Promise.all(
        then.map(async (line) => {
          if (line.kind !== 'addLabel' || line.labelId || !line.newLabel) return line;
          const made = await api.labels_create(draft.accountId, line.newLabel.trim());
          return { ...line, labelId: made.id, newLabel: null };
        }),
      );
      // They are there now, also when saving the rule itself fails.
      setDraft((d) => ({ ...d, then: lines }));
      const rule = inputOf({ ...draft, then: lines, enabled });
      await ruleCalls.save(rule, draft.revision ?? undefined, trial.said, enabled && ai && !blocked);
      onDone(true);
    } catch (e) {
      setError(readSiftError(e).message);
      setSaving(false);
    }
  };
  const tryIt = () => {
    const wrong = missingWhen(draft);
    if (wrong) return setError(wrong);
    void trial.start(inputOf({ ...draft, then: then.length ? then : [thenLine('star')] }));
  };

  const nextWhen = () =>
    WHEN.find((w) => !when.some((line) => whenKey(line) === whenKey(w)) && w.field !== 'recipient') ??
    WHEN[0];
  const nextThen = () =>
    THEN.find((t) => !then.some((line) => line.kind === t.kind))?.kind ?? ('addLabel' as const);
  const name = aiName(provider ?? 'claude_code');
  return (
    <form
      ref={form}
      tabIndex={-1}
      className="sift-form sift-rule"
      aria-label={draft.id ? `Rule ${draft.name}` : 'New rule'}
      onSubmit={(e) => {
        e.preventDefault();
        void save(draft.enabled || !blocked);
      }}
    >
      <section role="group" aria-label="When mail arrives">
        <h3>
          When mail arrives
          {accounts.length > 1 && (
            <>
              {' in '}
              {draft.id ? (
                accounts.find((a) => a.id === draft.accountId)?.name
              ) : (
                <Phrase
                  label="Account"
                  value={draft.accountId}
                  options={accounts.map((a) => ({ value: a.id, text: a.name }))}
                  onChange={(id) => {
                    const nameOf = (label: string) => own.find((l) => l.id === label)?.name;
                    const others = (labels[id] ?? []).filter((l) => l.kind === 'user');
                    change(moveTo(draft, id, nameOf, others));
                  }}
                />
              )}
            </>
          )}
        </h3>
        {when.map((line, i) => (
          <Line
            key={line.key}
            and={
              i > 0 && (
                <Phrase
                  label={`How line ${i + 1} is joined`}
                  value={draft.match}
                  options={[
                    { value: 'all', text: 'and' },
                    { value: 'any', text: 'or' },
                  ]}
                  onChange={(match) => change({ match: match as Draft['match'] })}
                />
              )
            }
            what={`condition ${i + 1}`}
            onRemove={
              when.length + Number(inWords) > 1
                ? () => change({ when: when.filter((l) => l.key !== line.key) })
                : undefined
            }
            phrase={
              <Phrase
                label={`Condition ${i + 1}`}
                value={whenKey(line)}
                options={[
                  ...WHEN.map((w) => ({ value: whenKey(w), text: w.phrase })),
                  ...(inWords ? [] : [{ value: 'about', text: ABOUT_PHRASE }]),
                ]}
                onChange={(value) => {
                  if (value === 'about')
                    return change({ when: when.filter((l) => l.key !== line.key), about: '' });
                  const next = WHEN.find((w) => whenKey(w) === value)!;
                  const keeps = next.field === line.field;
                  setWhen(line.key, {
                    ...line,
                    field: next.field,
                    op: next.op,
                    value: keeps ? line.value : '',
                  });
                }}
              />
            }
          >
            {line.op !== 'isTrue' && (
              <input
                className="sift-field"
                aria-label={`${WHEN.find((w) => whenKey(w) === whenKey(line))?.phrase}`}
                spellCheck={false}
                autoCapitalize="off"
                value={line.value}
                placeholder={WHEN.find((w) => whenKey(w) === whenKey(line))?.hint}
                onChange={(e) => setWhen(line.key, { ...line, value: e.target.value })}
                onBlur={() => {
                  const next = tidy(line);
                  if (next.op !== line.op || next.value !== line.value) setWhen(line.key, next);
                }}
              />
            )}
          </Line>
        ))}
        {inWords && (
          <Line
            and={when.length > 0 && 'and'}
            what="what it is about"
            onRemove={when.length ? () => change({ about: null }) : undefined}
            phrase={
              when.length ? (
                <span className="sift-rule-fixed">{ABOUT_PHRASE}</span>
              ) : (
                <Phrase
                  label="Condition 1"
                  value="about"
                  options={[
                    { value: 'about', text: ABOUT_PHRASE },
                    ...WHEN.map((w) => ({ value: whenKey(w), text: w.phrase })),
                  ]}
                  onChange={(value) => {
                    const next = WHEN.find((w) => whenKey(w) === value)!;
                    change({ about: null, when: [whenLine(next.field, next.op)] });
                  }}
                />
              )
            }
            note={
              provider && !excluded
                ? when.length
                  ? `Sift checks ${when.length > 1 ? 'the lines' : 'the line'} above first. Only mail that passes goes to ${name}.`
                  : `Add a condition, and only mail that passes it goes to ${name}.`
                : null
            }
          >
            <Grow
              label="About"
              value={about}
              max={300}
              hint={ABOUT_HINT}
              // Chosen just now, not opened with it.
              autoFocus={about === '' && initial.about === null}
              onChange={(text) => change({ about: text })}
            />
          </Line>
        )}
        <div className="sift-rule-add">
          <Add
            onClick={() => {
              const next = nextWhen();
              change({ when: [...when, whenLine(next.field, next.op)] });
            }}
          >
            Add a condition
          </Add>
          {!inWords && <Add onClick={sayAbout}>Say what it is about</Add>}
        </div>
        {inWords && !provider && <ConnectFirst to="tell what mail is about" />}
      </section>

      <section role="group" aria-label="Then">
        <h3>Then</h3>
        {then.map((line, i) => (
          <Line
            key={line.key}
            and={i > 0 && 'and'}
            what={`action ${i + 1}`}
            onRemove={
              then.length > 1
                ? () => change({ then: then.filter((l) => l.key !== line.key) }, true)
                : undefined
            }
            phrase={
              <Phrase
                label={`Action ${i + 1}`}
                value={line.kind}
                options={THEN.filter(
                  ({ kind }) =>
                    kind === line.kind ||
                    kind === 'addLabel' ||
                    // Nobody looks in Junk, and an AI can be wrong.
                    (!(kind === 'junk' && inWords) && !then.some((t) => t.kind === kind)),
                ).map((t) => ({ value: t.kind, text: t.phrase }))}
                onChange={(kind) => setThen(line.key, { ...thenLine(kind as RuleActionKind), key: line.key })}
              />
            }
          >
            <ThenValue line={line} labels={own} onChange={(next) => setThen(line.key, next)} />
          </Line>
        ))}
        <div className="sift-rule-add">
          <Add onClick={() => change({ then: [...then, thenLine(nextThen())] }, true)}>Add an action</Add>
        </div>
        {!inWords && ai && !provider && <ConnectFirst to="have replies ready" />}
      </section>

      <label className="sift-rule-name">
        <span>Name</span>
        <input
          className="sift-field"
          maxLength={60}
          value={draft.name}
          placeholder={suggestName(draft) || 'Name of the rule'}
          onChange={(e) => change({ name: e.target.value }, true)}
        />
      </label>

      {!(inWords && (!provider || excluded)) && (
        <TryRule
          trial={trial}
          ai={inWords ? name : null}
          narrowed={when.length > 0}
          disabled={missingWhen(draft) !== null}
          onTry={tryIt}
        />
      )}

      {ai && excluded && provider && (
        <p role="alert">You turned AI off for this account, so nobody could read its mail for this rule.</p>
      )}
      {ai && !blocked && <Consent name={name} draft={draft} />}
      {error && <p role="alert">{error}</p>}
      {deleting && onDelete ? (
        <div role="alertdialog" aria-label={`Delete ${draft.name}`} className="sift-confirm">
          <span>Delete this rule and its list of what it did? What it did to mail stays.</span>
          <Button type="button" size="sm" autoFocus onClick={() => setDeleting(false)}>
            Keep it
          </Button>
          <Button type="button" size="sm" variant="danger" onClick={onDelete}>
            Delete rule
          </Button>
        </div>
      ) : (
        <footer>
          {onDelete && (
            <Button type="button" variant="ghost" onClick={() => setDeleting(true)}>
              Delete
            </Button>
          )}
          <span />
          <Button type="button" onClick={() => onDone(false)}>
            Cancel
          </Button>
          {draft.enabled ? (
            <Button type="submit" variant="primary" disabled={saving}>
              {saving ? 'Saving…' : 'Save'}
            </Button>
          ) : (
            <>
              <Button type="button" disabled={saving} onClick={() => void save(false)}>
                Save for later
              </Button>
              <Button type="submit" variant="primary" disabled={saving || blocked}>
                {saving ? 'Saving…' : 'Save and turn on'}
              </Button>
            </>
          )}
        </footer>
      )}
    </form>
  );
}

/** What leaves the computer once the rule is on, said where it is turned on. */
function Consent({ name, draft }: { name: string; draft: Draft }) {
  const reads = draft.about !== null;
  const narrowed = draft.when.length > 0;
  const replies = draft.then.some((t) => t.kind === 'draftReply');
  return (
    <p>
      {reads &&
        `While this rule is on, ${name} gets each new message in your inbox${
          narrowed ? ' that passes the exact conditions' : ''
        } about 20 seconds after it arrives: the sender, the subject and the first 1,000 characters. `}
      {replies &&
        (reads
          ? 'For a reply it also gets the conversation and how you wrote to that person before. '
          : `For each reply ${name} gets the conversation and how you wrote to that person before. `)}
      {replies && 'The reply waits in For you until you send it. '}
      At most 500 messages a day for all your rules.
    </p>
  );
}

/** One line: how it is joined to the one before, the phrase, and what belongs to it. */
function Line({
  and,
  phrase,
  what,
  note,
  onRemove,
  children,
}: {
  and: ReactNode;
  phrase: ReactNode;
  what: string;
  note?: string | null;
  onRemove?: () => void;
  children: ReactNode;
}) {
  return (
    <div className="sift-rule-line">
      <span className="sift-rule-and">{and}</span>
      {phrase}
      <div>{children}</div>
      {onRemove ? (
        <IconButton type="button" size="sm" tip={`Remove ${what}`} onClick={onRemove}>
          <X size={14} />
        </IconButton>
      ) : (
        <span />
      )}
      {note && <small>{note}</small>}
    </div>
  );
}

/** A choice. As a phrase it reads as part of the sentence, without a box. */
function Phrase({
  label,
  value,
  options,
  boxed,
  onChange,
}: {
  label: string;
  value: string;
  options: { value: string; text: string }[];
  boxed?: boolean;
  onChange: (value: string) => void;
}) {
  return (
    <span className="sift-rule-phrase" data-boxed={boxed}>
      <select aria-label={label} value={value} onChange={(e) => onChange(e.target.value)}>
        {options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.text}
          </option>
        ))}
      </select>
      <ChevronDown size={13} aria-hidden />
    </span>
  );
}

const NEW = ' new';

function ThenValue({
  line,
  labels,
  onChange,
}: {
  line: ThenLine;
  labels: Label[];
  onChange: (next: ThenLine) => void;
}) {
  switch (line.kind) {
    case 'addLabel':
      return line.newLabel !== null ? (
        <span className="sift-rule-new">
          <input
            className="sift-field"
            aria-label="Name of the new label"
            autoFocus={line.newLabel === ''}
            value={line.newLabel}
            placeholder="Name of the new label"
            onChange={(e) => onChange({ ...line, newLabel: e.target.value })}
          />
          {labels.length > 0 && (
            <button type="button" className="sift-link" onClick={() => onChange({ ...line, newLabel: null })}>
              Choose one
            </button>
          )}
          <small>It is made when you save the rule.</small>
        </span>
      ) : (
        <Phrase
          boxed
          label="Label"
          value={line.labelId ?? ''}
          options={[
            { value: '', text: 'Choose a label' },
            // One that was deleted still shows that there was one.
            ...(line.labelId && !labels.some((l) => l.id === line.labelId)
              ? [{ value: line.labelId, text: '(deleted)' }]
              : []),
            ...labels.map((l) => ({ value: l.id, text: l.name })),
            { value: NEW, text: 'New label…' },
          ]}
          onChange={(value) =>
            onChange(
              value === NEW ? { ...line, labelId: null, newLabel: '' } : { ...line, labelId: value || null },
            )
          }
        />
      );
    case 'draftReply':
      return (
        <Grow
          label="What the reply says"
          value={line.value}
          max={500}
          hint="It goes out on Friday"
          onChange={(value) => onChange({ ...line, value })}
        />
      );
    case 'snooze':
      return (
        <Phrase
          boxed
          label="Until"
          value={line.value}
          options={Object.entries(UNTIL).map(([value, text]) => ({ value, text }))}
          onChange={(value) => onChange({ ...line, value })}
        />
      );
    case 'remind':
      return (
        <label className="sift-rule-days">
          <input
            className="sift-field num"
            type="number"
            aria-label="Days"
            min={REMIND_DAYS.least}
            max={REMIND_DAYS.most}
            value={line.value}
            onChange={(e) => onChange({ ...line, value: e.target.value })}
          />
          {line.value === '1' ? 'day' : 'days'}
        </label>
      );
    case 'notify':
      return <span className="sift-rule-aside">also when notifications are off</span>;
    default:
      return null;
  }
}

/** A field that is as tall as its text. */
function Grow({
  label,
  value,
  hint,
  max,
  autoFocus,
  onChange,
}: {
  label: string;
  value: string;
  hint: string;
  max: number;
  autoFocus?: boolean;
  onChange: (value: string) => void;
}) {
  const field = useRef<HTMLTextAreaElement>(null);
  useLayoutEffect(() => {
    const el = field.current;
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = `${el.scrollHeight + el.offsetHeight - el.clientHeight}px`;
  }, [value]);
  useEffect(() => {
    if (autoFocus) field.current?.focus();
    // Only when the line appears.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  return (
    <textarea
      ref={field}
      className="sift-field"
      rows={1}
      aria-label={label}
      maxLength={max}
      value={value}
      placeholder={hint}
      onChange={(e) => onChange(e.target.value)}
      onKeyDown={(e) => {
        // One thought, not a letter: Enter saves, like in the other fields.
        if (e.key !== 'Enter' || e.shiftKey || e.nativeEvent.isComposing) return;
        e.preventDefault();
        e.currentTarget.form?.requestSubmit();
      }}
    />
  );
}

function Add({ onClick, children }: { onClick: () => void; children: string }) {
  return (
    <button type="button" onClick={onClick}>
      <Plus size={13} aria-hidden /> {children}
    </button>
  );
}
