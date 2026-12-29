import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, expect, it, vi } from 'vitest';
import type { ThreadRow } from '../../app/ipc/types';
import { useSelection } from '../../stores/selectionStore';
import { useView } from '../../stores/viewStore';
import { useAnswerNext } from '../thread-view/answerNext';
import { setListContext } from './listCommands';
import { aimAt, RowMenu } from './RowMenu';

const threadsAction = vi.fn(async () => ({ gestureId: 'g1', operations: [] }));
vi.mock('../../app/ipc/commands', () => ({
  api: { threads_action: (...args: unknown[]) => threadsAction(...(args as [])) },
}));

const row = (id: string): ThreadRow => ({
  accountId: 'a',
  id,
  subject: id,
  snippet: '',
  participants: [{ n: 'Ann', e: 'ann@example.com' }],
  lastMessageAt: 0,
  messageCount: 1,
  unreadCount: 0,
  isStarred: false,
  hasAttachments: false,
  labelIds: [],
});
const openPicker = vi.fn();

function open(id: string) {
  const option = document.createElement('div');
  option.setAttribute('data-row-key', `a:${id}`);
  const aim = aimAt(option)!;
  render(<RowMenu at={{ x: 1, y: 1 }} {...aim} onClose={() => {}} />);
}

beforeEach(() => {
  threadsAction.mockClear();
  openPicker.mockClear();
  useSelection.setState({ focusedKey: null, selectedIds: new Set(), anchorKey: null });
  useView.setState({ openThread: { accountId: 'a', threadId: 'read' } });
  useAnswerNext.setState({ next: null });
  setListContext({ rows: [row('read'), row('gone')], openPicker });
});

it('works on the row it was opened for when that row leaves the list meanwhile', async () => {
  open('gone');
  setListContext({ rows: [row('read')], openPicker });
  fireEvent.click(await screen.findByRole('menuitem', { name: /^Trash/ }));
  await waitFor(() => expect(threadsAction).toHaveBeenCalled());
  expect(threadsAction).toHaveBeenCalledWith(
    expect.objectContaining({ targets: [{ accountId: 'a', threadId: 'gone' }] }),
  );
});

it('hands the same row to the pickers, and stars what it said it would star', async () => {
  open('gone');
  setListContext({ rows: [row('read'), { ...row('gone'), isStarred: true }], openPicker });
  fireEvent.click(await screen.findByRole('menuitem', { name: /^Star/ }));
  await waitFor(() =>
    expect(threadsAction).toHaveBeenCalledWith(
      expect.objectContaining({ action: { kind: 'star', on: true } }),
    ),
  );
  document.body.innerHTML = '';
  open('gone');
  setListContext({ rows: [row('read')], openPicker });
  fireEvent.click(await screen.findByRole('menuitem', { name: /^Snooze/ }));
  expect(openPicker).toHaveBeenCalledWith('snooze', [{ accountId: 'a', threadIds: ['gone'] }]);
});

it('forgets an answer that was asked for once another conversation is opened', async () => {
  open('gone');
  fireEvent.click(await screen.findByRole('menuitem', { name: /^Reply all/ }));
  expect(useAnswerNext.getState().next).toMatchObject({ threadId: 'gone', mode: 'reply_all' });
  useView.setState({ openThread: { accountId: 'a', threadId: 'read' } });
  expect(useAnswerNext.getState().next).toBeNull();
});
