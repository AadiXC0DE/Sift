import { useCallback, useEffect, useRef, useState } from 'react';
import { api } from '../../app/ipc/commands';
import type { Account } from '../../app/ipc/types';
import { readSiftError } from '../../lib/siftError';
import { useAccounts } from '../../stores/accountsStore';
import { Button } from '../../ui/Button';
import { AddressForm } from './AddressForm';
import { addresses, type Suggestion } from './ipc';
import { gmailSettings, sendersOf, type Sender } from './senders';
import '../../styles/addresses.css';

/** What is open under an account: one of its addresses, or a new one. */
type Open = { email: string } | { start?: Suggestion } | null;

const put = (account: Account) =>
  useAccounts.setState((s) => ({ accounts: s.accounts.map((a) => (a.id === account.id ? account : a)) }));

/**
 * Settings → Accounts: the addresses an account writes from. With one address
 * there are only two links, and the list begins with the second one.
 */
export function AccountAddresses({ account }: { account: Account }) {
  const [open, setOpen] = useState<Open>(null);
  const [found, setFound] = useState<Suggestion[]>([]);
  const root = useRef<HTMLDivElement>(null);
  const senders = sendersOf(account);
  const several = senders.length > 1;
  // Gmail’s own list is the answer where it can be read.
  const listed = account.auth_kind === 'oauth';

  const look = useCallback(
    () =>
      addresses
        .suggest(account.id)
        .then(setFound)
        .catch(() => {}),
    [account.id],
  );
  useEffect(() => {
    void look();
    if (listed) void addresses.refresh(account.id).then(put, () => {});
  }, [account.id, listed, look]);

  /** Back to where the form was opened, so the keyboard keeps its place. */
  const close = (changed?: Account) => {
    const at = open && 'email' in open ? open.email : 'new';
    if (changed) {
      put(changed);
      void look();
    }
    setOpen(null);
    requestAnimationFrame(() => {
      const buttons = [...(root.current?.querySelectorAll<HTMLElement>('[data-address]') ?? [])];
      (buttons.find((b) => b.dataset.address === at) ?? buttons.at(-1))?.focus();
    });
  };
  const dismiss = (s: Suggestion) => {
    setFound((all) => all.filter((x) => x.email !== s.email));
    void addresses.remove(account.id, s.email).catch(() => {});
  };
  const editing = open && 'email' in open ? open.email : null;
  const adding = open && !('email' in open) ? open : null;
  const form = (sender: Sender) => (
    <AddressForm key={sender.email} account={account} sender={sender} onDone={close} />
  );

  return (
    <div className="sift-addresses" ref={root}>
      {several && (
        <ul aria-label={`Addresses of ${account.email}`}>
          {senders.map((s) => (
            <li key={s.email} data-open={editing === s.email || undefined}>
              {editing === s.email ? (
                <h4>{s.email}</h4>
              ) : (
                <button
                  type="button"
                  className="sift-address"
                  data-address={s.email}
                  onClick={() => setOpen({ email: s.email })}
                >
                  <span>
                    <b>{s.email}</b>
                    {s.name}
                  </span>
                  {s.isDefault && <em>For new mail</em>}
                  <i aria-hidden>Edit</i>
                </button>
              )}
              <Trouble account={account} sender={s} />
              {editing === s.email && form(s)}
            </li>
          ))}
        </ul>
      )}
      {!several && editing && form(senders[0])}
      {!listed && !adding && !!found.length && (
        <ul aria-label="Addresses you have sent from">
          {found.map((s) => (
            <li key={s.email} className="sift-address-found">
              <span>
                You have also sent mail from <b>{s.email}</b>.
              </span>
              <Button size="sm" onClick={() => setOpen({ start: s })} aria-label={`Add ${s.email}`}>
                Add
              </Button>
              <Button
                size="sm"
                variant="ghost"
                onClick={() => dismiss(s)}
                aria-label={`Not needed: ${s.email}`}
              >
                Not needed
              </Button>
            </li>
          ))}
        </ul>
      )}
      {adding && !listed && (
        <AddressForm key={adding.start?.email ?? ''} account={account} start={adding.start} onDone={close} />
      )}
      {adding && listed && <InGmail account={account} hidden={found} onDone={close} />}
      {!open && (
        <p>
          {!several && (
            <button
              type="button"
              className="sift-link"
              data-address={account.email}
              onClick={() => setOpen({ email: account.email })}
            >
              Name and signature
            </button>
          )}
          <button type="button" className="sift-link" data-address="new" onClick={() => setOpen({})}>
            Add another address
          </button>
        </p>
      )}
    </div>
  );
}

function Trouble({ account, sender }: { account: Account; sender: Sender }) {
  const { known } = sender;
  if (!known?.gone && !known?.sentAs) return null;
  const openGmail = () => void api.app_open_url(gmailSettings(account.email)).catch(() => {});
  return (
    <p className="sift-address-trouble">
      {known.gone
        ? 'No longer in Gmail under “Send mail as”, so nothing can be sent from it. '
        : `Gmail sends this as ${known.sentAs}. Add it there under Settings, Accounts, Send mail as. `}
      <button type="button" className="sift-link" onClick={openGmail}>
        Open Gmail
      </button>
      {!known.gone && (
        <button
          type="button"
          className="sift-link"
          onClick={() => void addresses.tryAgain(account.id, sender.email).then(put, () => {})}
        >
          Try again
        </button>
      )}
    </p>
  );
}

/** With “Sign in with Google” the list is Gmail’s, and it is read again. */
function InGmail({
  account,
  hidden,
  onDone,
}: {
  account: Account;
  hidden: Suggestion[];
  onDone: (changed?: Account) => void;
}) {
  const [said, setSaid] = useState<string | null>(null);
  const before = account.addresses?.length ?? 0;
  const look = async (asked: boolean) => {
    try {
      const now = await addresses.refresh(account.id);
      if ((now.addresses?.length ?? 0) > before) return onDone(now);
      if (asked) setSaid('Nothing new. Gmail lists an address once you have confirmed it.');
    } catch (e) {
      if (asked) setSaid(readSiftError(e).message);
    }
  };
  const again = useRef(look);
  again.current = look;
  useEffect(() => {
    // Back from the browser, where it was just added.
    const back = () => void again.current(false);
    window.addEventListener('focus', back);
    return () => window.removeEventListener('focus', back);
  }, []);
  return (
    <div className="sift-address-gmail">
      <p>
        Gmail decides which addresses this account can use. Add one there under Settings, Accounts, Send mail
        as, and it appears here.
      </p>
      {hidden.map((s) => (
        <div key={s.email} className="sift-address-found">
          <span>
            <b>{s.email}</b> is in Gmail already.
          </span>
          <Button
            size="sm"
            aria-label={`Add ${s.email}`}
            onClick={() =>
              void addresses
                .save(account.id, {
                  email: s.email,
                  name: s.name,
                  signatureHtml: null,
                  isDefault: false,
                  isNew: true,
                })
                .then(onDone, (e) => setSaid(readSiftError(e).message))
            }
          >
            Add
          </Button>
        </div>
      ))}
      {said && <p role="status">{said}</p>}
      <footer>
        <Button
          size="sm"
          variant="primary"
          autoFocus
          onClick={() => void api.app_open_url(gmailSettings(account.email)).catch(() => {})}
        >
          Open Gmail
        </Button>
        <Button size="sm" onClick={() => void look(true)}>
          Look again
        </Button>
        <Button size="sm" variant="ghost" onClick={() => onDone()}>
          Cancel
        </Button>
      </footer>
    </div>
  );
}
