/** Puts the user's own actions on their keys and into the command palette. */
import type { OwnAction } from '../../app/ipc/types';
import { engine } from '../../keymap/engine';
import { useSelection } from '../../stores/selectionStore';
import { useView } from '../../stores/viewStore';
import { performSteps } from '../actions/steps';
import { registerCommandProvider } from '../palette/registry';
import {
  advanceFrom,
  hasListContext,
  resolveCommandTargets,
  type RemovingCommand,
} from '../thread-list/listCommands';
import { keyId, leaves, ownActions, stepsNow } from './ownActions';

export function runOwnAction(action: OwnAction, groups = resolveCommandTargets('list')): void {
  const targets = groups.flatMap((g) =>
    g.threadIds.map((threadId) => ({ accountId: g.accountId, threadId })),
  );
  if (!targets.length) return;
  // Moved on first, while the neighbours in the list are still known.
  const gone = leaves(action);
  const { openThread } = useView.getState();
  const { focusedKey } = useSelection.getState();
  if (gone) advanceFrom(gone as RemovingCommand, groups);
  void performSteps(stepsNow(action), targets).then((done) => {
    if (done || !gone) return;
    // It is all as it was, so the user is back where they were as well.
    useSelection.getState().setFocus(focusedKey);
    if (openThread) useView.getState().setOpenThread(openThread);
  });
}

engine.subscribe(({ action }) => {
  if (!action.startsWith('own-')) return false;
  const own = ownActions().find((a) => `own-${a.id}` === action);
  if (own) runOwnAction(own);
  return true;
});

registerCommandProvider(() =>
  ownActions().map((action) => ({
    id: `own-${action.id}`,
    title: action.name,
    section: 'Your actions',
    binding: keyId(action.id),
    when: hasListContext,
    run: () => runOwnAction(action),
  })),
);
