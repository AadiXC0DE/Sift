import { toast } from 'sonner';
import type { ThreadDetail } from '../../app/ipc/types';
import { readSiftError } from '../../lib/siftError';
import { useSettings } from '../../stores/settingsStore';
import type { Submenu } from '../../ui/Menu';
import { registerUndo, undoGesture } from '../actions/dispatch';
import { useAi } from '../ai/aiStore';
import { sorting } from './ipc';
import { useTabs } from './tabsStore';
import '../../styles/tabs.css';

/** Put a conversation in a tab in words, or take it out of the one it is in. */
async function move(thread: ThreadDetail, tab: string | null, label: string): Promise<void> {
  const target = { accountId: thread.accountId, threadId: thread.id };
  try {
    const before = await sorting.move(target, tab);
    const id = crypto.randomUUID();
    registerUndo(id, label, () => sorting.undo(target, before));
    toast(label, {
      action: { label: 'Undo (z)', onClick: () => void undoGesture(id) },
      duration: useSettings.getState().settings.undoToastDuration * 1000 || 8000,
    });
  } catch (e) {
    toast.error(readSiftError(e).message);
  }
}

/** Which tab the open conversation is in, and why. */
export function InTab({ thread }: { thread: ThreadDetail }) {
  const { inTab } = thread;
  if (!inTab) return null;
  const reason = inTab.byUser ? 'you put it there' : inTab.reason || 'fits your description';
  return (
    <div className="sift-in-tab">
      <span>
        In {inTab.name}: {reason}
      </span>
      <button className="sift-link" onClick={() => void move(thread, null, `Taken out of ${inTab.name}`)}>
        Doesn’t belong here
      </button>
    </div>
  );
}

/** For the menu of a conversation: the tabs it could be put in. */
export function useMoveToTab(thread: ThreadDetail): Submenu[] {
  const tabs = useTabs((s) => s.tabs);
  const excluded = useAi((s) => s.status?.excludedAccounts.includes(thread.accountId));
  const others = tabs.filter((t) => t.words != null && t.id !== thread.inTab?.tabId);
  if (!others.length || excluded || !thread.labelIds.includes('INBOX')) return [];
  return [
    {
      label: 'Move to tab',
      items: others.map((t) => ({
        label: t.name,
        action: () => void move(thread, t.id, `Moved to ${t.name}`),
      })),
    },
  ];
}
