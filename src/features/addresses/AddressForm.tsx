import React, { Suspense, useId, useState } from 'react';
import { api } from '../../app/ipc/commands';
import type { Account } from '../../app/ipc/types';
import { readSiftError } from '../../lib/siftError';
import { Button } from '../../ui/Button';
import { Switch } from '../../ui/Switch';
import { addresses, type Suggestion } from './ipc';
import { gmailSettings, type Sender } from './senders';

// The editor is large, and most visits to Settings don’t need it.
const SignatureEditor = React.lazy(() => import('./SignatureEditor'));

/** Name, signature and use of one address, or a new one. */
export function AddressForm({
  account,
  sender,
  start,
  onDone,
}: {
  account: Account;
  /** The address to edit; without one it is a new one. */
  sender?: Sender;
  start?: Suggestion;
  /** With the account as it is now, or without it when nothing changed. */
  onDone: (changed?: Account) => void;
}) {
  const id = useId();
  const main = sender?.isMain ?? false;
  const known = sender?.known;
  const [email, setEmail] = useState(start?.email ?? '');
  const [name, setName] = useState((main ? account.display_name : (known?.name ?? start?.name)) ?? '');
  const [same, setSame] = useState(!main && (known?.signatureHtml ?? null) === null);
  const [signature, setSignature] = useState(sender?.signature ?? account.signature_html ?? '');
  const [isDefault, setDefault] = useState(sender?.isDefault ?? false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [removing, setRemoving] = useState<string | null>(null);

  const run = async (work: Promise<Account>) => {
    setBusy(true);
    setError(null);
    try {
      onDone(await work);
    } catch (e) {
      setError(readSiftError(e).message);
      setBusy(false);
    }
  };
  const save = () =>
    run(
      addresses.save(account.id, {
        email: sender?.email ?? email.trim(),
        name: name.trim() || null,
        signatureHtml: same ? null : signature,
        isDefault: isDefault && !sender?.isDefault,
        isNew: !sender,
      }),
    );
  const askRemove = async () => {
    const waiting = await addresses.scheduled(account.id, sender!.email).catch(() => 0);
    const still =
      waiting === 1
        ? 'The message you scheduled from it still leaves from it.'
        : waiting > 1
          ? `The ${waiting} messages you scheduled from it still leave from it.`
          : 'Mail that came to it is then answered from your address for new mail.';
    setRemoving(`Sift forgets this address with its name and signature. ${still}`);
  };

  return (
    <form
      className="sift-address-form"
      aria-label={sender ? `Edit ${sender.email}` : 'Add an address'}
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
      onKeyDown={(e) => {
        if (e.key !== 'Escape') return;
        e.stopPropagation();
        onDone();
      }}
    >
      {!sender && (
        <>
          <label htmlFor={`${id}-email`}>Address</label>
          <input
            id={`${id}-email`}
            className="sift-field"
            type="text"
            inputMode="email"
            autoComplete="off"
            spellCheck={false}
            autoFocus
            placeholder="hello@company.example"
            value={email}
            onChange={(e) => setEmail(e.target.value)}
          />
        </>
      )}
      <label htmlFor={`${id}-name`}>Name</label>
      <input
        id={`${id}-name`}
        className="sift-field"
        autoFocus={!!sender}
        maxLength={100}
        placeholder={(!main && account.display_name) || 'What people see next to the address'}
        value={name}
        onChange={(e) => setName(e.target.value)}
      />
      <span>Signature</span>
      <div>
        {!main && <Switch checked={same} onChange={setSame} label={`Same as ${account.email}`} />}
        {!same && (
          <Suspense fallback={<div className="sift-signature" />}>
            <SignatureEditor
              html={signature}
              label={`Signature of ${sender?.email ?? 'the new address'}`}
              onChange={setSignature}
            />
          </Suspense>
        )}
      </div>
      {(!main || !!account.addresses?.length) && (
        <>
          <span>New mail</span>
          <div>
            {sender?.isDefault ? (
              <p>From this address. To change that, choose another one for it.</p>
            ) : (
              <Switch checked={isDefault} onChange={setDefault} label="Write new mail from this address" />
            )}
          </div>
        </>
      )}
      {!sender && (
        <p className="sift-address-hint">
          Gmail has to know the address too, or it changes it to {account.email}. Add it there under Settings,
          Accounts, Send mail as.{' '}
          <button
            type="button"
            className="sift-link"
            onClick={() => void api.app_open_url(gmailSettings(account.email)).catch(() => {})}
          >
            Open Gmail
          </button>
        </p>
      )}
      {error && <p role="alert">{error}</p>}
      <footer>
        <Button type="submit" size="sm" variant="primary" disabled={busy || (!sender && !email.trim())}>
          {sender ? 'Save' : 'Add'}
        </Button>
        <Button size="sm" type="button" onClick={() => onDone()}>
          Cancel
        </Button>
        {sender && !main && removing === null && (
          <Button size="sm" type="button" variant="ghost" onClick={() => void askRemove()}>
            Remove address
          </Button>
        )}
      </footer>
      {removing !== null && (
        <div role="alertdialog" aria-label={`Remove ${sender!.email}`} className="sift-confirm">
          <span>{removing}</span>
          <Button size="sm" type="button" onClick={() => setRemoving(null)}>
            Keep address
          </Button>
          <Button
            size="sm"
            type="button"
            variant="danger"
            disabled={busy}
            onClick={() => void run(addresses.remove(account.id, sender!.email))}
          >
            Remove from Sift
          </Button>
        </div>
      )}
    </form>
  );
}
