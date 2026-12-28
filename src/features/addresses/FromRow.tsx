import { useEffect, useState } from 'react';
import { Select } from '@base-ui/react/select';
import { Check, ChevronDown } from 'lucide-react';
import { api } from '../../app/ipc/commands';
import { useAccounts } from '../../stores/accountsStore';
import { pushSurface } from '../../ui/overlayStack';
import { addresses } from './ipc';
import { gmailSettings, senderOf, sendersOf, type Sender } from './senders';
import '../../styles/addresses.css';

export interface From {
  accountId: string;
  email: string;
}

/** Two accounts may both write from one address, so the account is part of it. */
const keyOf = (f: From): string => `${f.accountId}/${f.email.toLowerCase()}`;

/** Who a message is from. There is nothing to see while there is one address. */
export function FromRow({
  from,
  disabled,
  onChange,
}: {
  from: From;
  disabled?: boolean;
  onChange: (from: From) => void;
}) {
  const accounts = useAccounts((s) => s.accounts);
  const [open, setOpen] = useState(false);
  // The menu owns the keyboard, and Escape closes it and not the message.
  useEffect(() => (open ? pushSurface({ kind: 'native' }) : undefined), [open]);
  const groups = accounts.map((account) => ({ account, senders: sendersOf(account) }));
  const all = groups.flatMap((g) => g.senders);
  const sender = senderOf(accounts, from.accountId, from.email || null);
  const missing = from.email !== '' && !sender;
  if (all.length < 2 && !missing) return null;
  const grouped = groups.length > 1 && all.length > groups.length;
  return (
    <>
      <div className="sift-compose-row">
        <span aria-hidden>From</span>
        <Select.Root
          value={keyOf(from)}
          onValueChange={(key) => {
            const next = all.find((s) => keyOf(s) === key);
            if (next) onChange({ accountId: next.accountId, email: next.email });
          }}
          open={open}
          onOpenChange={setOpen}
          disabled={disabled}
        >
          <Select.Trigger className="sift-from" aria-label="From">
            {from.email && <Who name={sender?.name ?? ''} email={sender?.email ?? from.email} />}
            <ChevronDown size={14} aria-hidden />
          </Select.Trigger>
          <Select.Portal>
            <Select.Positioner
              className="sift-from-menu"
              sideOffset={4}
              align="start"
              alignItemWithTrigger={false}
            >
              <Select.Popup aria-label="From" data-grouped={grouped || undefined}>
                {groups.map(({ account, senders }) => (
                  <Select.Group key={account.id} aria-label={account.email}>
                    {senders.map((s) => (
                      <Item key={s.email} sender={s} />
                    ))}
                  </Select.Group>
                ))}
              </Select.Popup>
            </Select.Positioner>
          </Select.Portal>
        </Select.Root>
      </div>
      <Trouble from={from} sender={sender} />
    </>
  );
}

function Who({ name, email }: { name: string; email: string }) {
  return (
    <span className="sift-from-who">
      {name && <b>{name} </b>}
      <span>{email}</span>
    </span>
  );
}

function Item({ sender }: { sender: Sender }) {
  const { known } = sender;
  return (
    <Select.Item value={keyOf(sender)} label={sender.name || sender.email}>
      <Select.ItemIndicator>
        <Check size={14} aria-hidden />
      </Select.ItemIndicator>
      <Who name={sender.name} email={sender.email} />
      {(known?.gone || known?.sentAs) && <em>{known.gone ? 'Not in Gmail' : 'Changed by Gmail'}</em>}
    </Select.Item>
  );
}

/** Why a message from this address can’t leave, and what to do about it. */
function Trouble({ from, sender }: { from: From; sender: Sender | undefined }) {
  const account = useAccounts((s) => s.accounts.find((a) => a.id === from.accountId));
  if (!account || !from.email) return null;
  if (!sender || sender.known?.gone)
    return (
      <p className="sift-from-note" role="status">
        {sender
          ? 'Gmail doesn’t let you send from this address any more. Choose another one.'
          : 'This address is no longer in Sift. Choose another one, or add it again in Settings.'}
      </p>
    );
  if (!sender.known?.sentAs) return null;
  const again = () =>
    void addresses
      .tryAgain(account.id, sender.email)
      .then(() => useAccounts.getState().refresh())
      .catch(() => {});
  return (
    <p className="sift-from-note" role="status">
      Gmail changed this address to {sender.known.sentAs}. Add it in Gmail under Settings, Accounts, Send mail
      as, then try again.{' '}
      <button
        type="button"
        className="sift-link"
        onClick={() => void api.app_open_url(gmailSettings(account.email)).catch(() => {})}
      >
        Open Gmail
      </button>{' '}
      <button type="button" className="sift-link" onClick={again}>
        Try again
      </button>
    </p>
  );
}
