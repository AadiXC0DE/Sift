import { toast } from 'sonner';
import type { ThreadDetail } from '../../app/ipc/types';
import { readSiftError } from '../../lib/siftError';
import { useSettings } from '../../stores/settingsStore';
import { registerUndo, undoGesture } from '../actions/dispatch';
import { registerCommand } from '../palette/registry';
import { advanceFrom, listRows, resolveCommandTargets, type ListScope } from '../thread-list/listCommands';
import { prepared } from './ipc';
import { useAi } from '../ai/aiStore';
import { helps } from '../for-you/store';

const keepsTrack = (): boolean => helps(useAi.getState().status);
const rowWaits = (accountId: string, threadId: string): boolean =>
  listRows().some((r) => r.accountId === accountId && r.id === threadId && r.waiting != null);

/** Whether “Done” means something for the open conversation. */
export const canBeDone = (t: ThreadDetail): boolean =>
  keepsTrack() && (t.prepared?.waiting === true || rowWaits(t.accountId, t.id));

/** Nothing more is needed from the user here. Changes no mail, and `z` takes it back. */
export async function markDone(scope: ListScope): Promise<void> {
  const groups = resolveCommandTargets(scope);
  const targets = groups.flatMap(({ accountId, threadIds }) =>
    threadIds.map((threadId) => ({ accountId, threadId })),
  );
  if (!keepsTrack() || !targets.length) return;
  advanceFrom('done', groups);
  try {
    await prepared.done(targets, true);
  } catch (e) {
    toast.error(readSiftError(e).message);
    return;
  }
  const label = targets.length > 1 ? `${targets.length} conversations done` : 'Done';
  const id = crypto.randomUUID();
  registerUndo(id, label, () => prepared.done(targets, false));
  toast(label, {
    action: { label: 'Undo (z)', onClick: () => void undoGesture(id) },
    duration: useSettings.getState().settings.undoToastDuration * 1000 || 8000,
  });
}

registerCommand({
  id: 'list-done',
  title: 'Mark as done',
  section: 'Actions',
  binding: 'list:done',
  when: () =>
    keepsTrack() &&
    resolveCommandTargets('list').some((g) => g.threadIds.some((id) => rowWaits(g.accountId, id))),
  run: () => markDone('list'),
});
