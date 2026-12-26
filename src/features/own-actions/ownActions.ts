/** The user's own actions: a name for several steps, kept in the settings. */
import type { OwnAction, OwnStep } from '../../app/ipc/types';
import { useSettings } from '../../stores/settingsStore';
import type { Step, StepKind } from '../actions/steps';
import { parseWhen } from '../snooze/when';

export const STEP_NAMES: Record<StepKind, string> = {
  label: 'Add label',
  unlabel: 'Remove label',
  archive: 'Archive',
  markRead: 'Mark as read',
  markUnread: 'Mark as unread',
  star: 'Star',
  unstar: 'Unstar',
  snooze: 'Snooze until',
  trash: 'Move to Trash',
  spam: 'Mark as spam',
};
/** These take the conversation out of the list, so only one makes sense. */
const LEAVES = new Set<StepKind>(['archive', 'snooze', 'trash', 'spam']);
const MOST = 30;

export const keyId = (id: string): string => `global:own-${id}`;

/** What is wrong with an action, in a sentence, or null. */
export function problem(action: OwnAction, others: OwnAction[]): string | null {
  const name = action.name.trim().toLowerCase();
  if (!name) return 'Give the action a name.';
  if (others.some((o) => o.name.toLowerCase() === name))
    return `There is already an action named “${action.name}”.`;
  if (!action.steps.length) return 'Add at least one step.';
  for (const step of action.steps) {
    if ((step.what === 'label' || step.what === 'unlabel') && !step.label) return 'Choose a label.';
    if (step.what === 'snooze' && parseWhen(step.when) === null) {
      return `Sift doesn’t understand “${step.when}”. Try tomorrow, monday 9am or 2 weeks.`;
    }
  }
  if (action.steps.filter((s) => LEAVES.has(s.what)).length > 1) {
    return 'Archive, snooze, Trash and spam exclude each other. Keep one.';
  }
  return null;
}

/** What is stored may have been written by hand or by a newer Sift. */
export function readActions(stored: unknown): OwnAction[] {
  if (!Array.isArray(stored)) return [];
  const actions: OwnAction[] = [];
  for (const raw of stored.slice(0, MOST) as Partial<OwnAction>[]) {
    if (!raw || typeof raw.id !== 'string' || typeof raw.name !== 'string' || !Array.isArray(raw.steps))
      continue;
    const steps = raw.steps
      .filter((s): s is OwnStep => !!s && typeof s.what === 'string' && s.what in STEP_NAMES)
      .map((s) => ({ what: s.what, label: String(s.label ?? ''), when: String(s.when ?? '') }));
    const action = { id: raw.id, name: raw.name, steps };
    if (!problem(action, actions)) actions.push(action);
  }
  return actions;
}

export const ownActions = (): OwnAction[] => readActions(useSettings.getState().settings.customActions);

/** “Add Paperless, mark as read, archive”. */
export function describeAction(action: OwnAction): string {
  const text = action.steps
    .map((s) => {
      if (s.what === 'label') return `Add ${s.label}`;
      if (s.what === 'unlabel') return `Remove ${s.label}`;
      if (s.what === 'snooze') return `Snooze until ${s.when}`;
      return STEP_NAMES[s.what];
    })
    .map((t, i) => (i ? t[0].toLowerCase() + t.slice(1) : t));
  return text.join(', ');
}

/** The steps as they are now: “tomorrow” is a different day each time. */
export const stepsNow = (action: OwnAction): Step[] =>
  action.steps.map((s) => ({
    what: s.what,
    label: s.label,
    until: s.what === 'snooze' ? parseWhen(s.when) : null,
  }));

/** The step after which the conversation is gone from the list, if any. */
export const leaves = (action: OwnAction): StepKind | undefined =>
  action.steps.find((s) => LEAVES.has(s.what))?.what;
