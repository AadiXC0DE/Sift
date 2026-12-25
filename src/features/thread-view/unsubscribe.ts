import { toast } from 'sonner';
import { api } from '../../app/ipc/commands';
import { readSiftError } from '../../lib/siftError';
import { useUi } from '../../stores/uiStore';

/**
 * Unsubscribe from a message's list. Resolves to true only when the sender
 * confirmed a one-click request. When the list needs a web page or an email,
 * the user is offered exactly that step rather than having it done silently.
 */
export async function unsubscribe(accountId: string, messageId: string): Promise<boolean> {
  try {
    const result = await api.unsubscribe(accountId, messageId);
    if (result.done) {
      toast.success('Unsubscribed');
      return true;
    }
    const { url, mailto } = result;
    if (url) {
      toast('This list unsubscribes on its website', {
        description: new URL(url).hostname,
        action: { label: 'Open page', onClick: () => void api.app_open_url(url) },
        duration: 15_000,
      });
    } else if (mailto) {
      const link = new URL(mailto);
      toast('This list unsubscribes by email', {
        action: {
          label: 'Write it',
          onClick: () =>
            useUi.getState().setCompose({
              mode: 'new',
              prefill: {
                to: [decodeURIComponent(link.pathname)],
                subject: link.searchParams.get('subject') ?? 'unsubscribe',
                body: link.searchParams.get('body') ?? '',
              },
            }),
        },
        duration: 15_000,
      });
    } else {
      toast.error(result.detail ?? 'This message has no working unsubscribe link.');
    }
  } catch (e) {
    toast.error(readSiftError(e).message);
  }
  return false;
}
