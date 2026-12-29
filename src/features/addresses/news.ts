import { toast } from 'sonner';
import { api } from '../../app/ipc/commands';
import type { Account } from '../../app/ipc/types';
import { addresses } from './ipc';
import { gmailSettings } from './senders';

/**
 * Gmail put the main address in place of the one a message was written from.
 * It says nothing about that, so Sift does, once, and when somebody looks.
 */
export function tellWhatGmailChanged(accounts: Account[]): void {
  const changed = accounts.flatMap((account) =>
    (account.addresses ?? []).filter((a) => a.sentAs && !a.told).map((a) => ({ account, a })),
  );
  if (!changed.length) return;
  if (document.visibilityState === 'hidden') {
    document.addEventListener('visibilitychange', () => tellWhatGmailChanged(accounts), { once: true });
    return;
  }
  for (const { account, a } of changed) {
    const say = () =>
      toast.warning(`Gmail sent this as ${a.sentAs}`, {
        id: `address-${account.id}/${a.email}`,
        description: `Add ${a.email} in Gmail under Settings, Accounts, Send mail as, then try again.`,
        duration: Infinity,
        closeButton: true,
        action: {
          label: 'Open Gmail',
          onClick: () => void api.app_open_url(gmailSettings(account.email)).catch(() => {}),
        },
      });
    // Noted first, so that it comes only once.
    void addresses.told(account.id, a.email).then(say, say);
  }
}
