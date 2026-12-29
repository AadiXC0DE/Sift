import { toast } from 'sonner';
import { api } from '../../app/ipc/commands';
import type { Address, MessageBody, MessageMeta } from '../../app/ipc/types';
import { readSiftError } from '../../lib/siftError';
import { useAccounts } from '../../stores/accountsStore';
import { useSettings } from '../../stores/settingsStore';
import { ownAddresses, senderOf, type Sender } from '../addresses/senders';
import { newDraftId } from '../compose/draftQueue';
import { quoteHtml } from '../compose/quote';
import {
  pickParent,
  replyAllRecipients,
  replyRecipients,
  replySubject,
  textToHtml,
} from '../compose/replyContext';
import { composedBodyHtml } from '../compose/signature';
import { sendToast, undoSend } from '../on-the-way/onTheWay';
import type { Ready } from './ipc';
import { useForYou } from './store';

/** The message being answered, for the quote below. It is short on time. */
async function body(accountId: string, messageId: string): Promise<MessageBody | null> {
  for (let attempt = 0; attempt < 4; attempt += 1) {
    const found = await api.message_body(accountId, messageId).catch(() => null);
    if (found?.state !== 'loading') return found;
    await new Promise((r) => setTimeout(r, 200 * (attempt + 1)));
  }
  return null;
}

/** Who a text goes to. A follow-up goes to everybody the first message went to. */
export function peopleFor(item: Ready, messages: MessageMeta[]): { to: Address[]; cc: Address[] } {
  const parent = pickParent(messages);
  const own = ownAddresses(useAccounts.getState().accounts);
  if (!parent) return { to: [], cc: [] };
  return item.kind === 'followUp'
    ? replyAllRecipients(parent, own)
    : { to: replyRecipients(parent, own), cc: [] };
}

/** Which address it leaves from: the one the mail came to. */
export function senderFor(accountId: string, messages: MessageMeta[]): Sender | undefined {
  const { accounts } = useAccounts.getState();
  return senderOf(accounts, accountId, pickParent(messages)?.replyFrom) ?? senderOf(accounts, accountId);
}

/**
 * Send a text the user has read and said yes to, the way the composer would:
 * same recipients, subject, signature, quote and time to take it back.
 */
export async function sendReply(item: Ready, text: string): Promise<boolean> {
  const { accountId, id: threadId } = item.row;
  try {
    const { messages } = await api.thread_get(accountId, threadId);
    const parent = pickParent(messages);
    if (!parent) throw new Error('empty');
    const sender = senderFor(accountId, messages);
    const people = peopleFor(item, messages);
    const answered = await body(accountId, parent.id);
    const quote =
      answered?.state === 'ready'
        ? quoteHtml({
            html: answered.html,
            text: answered.text,
            from: parent.from,
            date: parent.internalDate,
          })
        : '';
    const rest = composedBodyHtml(sender?.signature ?? '', quote).replace(/^<p><\/p>/, '');
    const saved = await api.drafts_upsert({
      expectedRevision: 0,
      draft: {
        localId: newDraftId(),
        accountId,
        fromEmail: sender?.email,
        threadId,
        inReplyToMessageId: parent.id,
        mode: item.kind === 'followUp' ? 'reply_all' : 'reply',
        toJson: people.to,
        ccJson: people.cc,
        bccJson: [],
        subject: replySubject(parent.subject),
        bodyHtml: textToHtml(text) + rest,
        attachmentsJson: [],
        revision: 1,
        state: 'editing',
      },
    });
    const wait = useSettings.getState().settings.undoSendDelay * 1000;
    const { opId } = await api.drafts_send({
      localId: saved.localId,
      revision: saved.revision,
      notBefore: Date.now() + wait,
    });
    toast('Sending…', {
      id: sendToast(opId),
      action: {
        label: 'Undo',
        onClick: () => {
          useForYou.getState().restore(item);
          void undoSend(opId);
        },
      },
      duration: Math.max(4000, wait),
    });
    return true;
  } catch (e) {
    toast.error(readSiftError(e).message || 'This couldn’t be sent. Open it to try again.');
    return false;
  }
}
