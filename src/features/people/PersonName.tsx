import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Popover } from '@base-ui/react/popover';
import type { Address } from '../../app/ipc/types';
import { withShortcut } from '../../keymap/format';
import { pushSurface } from '../../ui/overlayStack';
import { people, type Person } from './ipc';
import { PersonCard } from './PersonCard';
import { cardId, usePersonCard } from './personStore';
import { notesSaved } from './useNote';

const unknown = (email: string): Person => ({
  email,
  others: [],
  first: null,
  theyWrote: null,
  youWrote: null,
  conversations: [],
  more: false,
  files: [],
  note: '',
  meeting: null,
});

/** A name in a message. It opens what is known about that person, in place. */
export function PersonName({
  address,
  accountId,
  messageId,
  face,
  className = '',
  children,
}: {
  address: Address;
  accountId: string;
  messageId: string;
  /** The organization whose logo the message may carry. */
  face?: string;
  className?: string;
  children: ReactNode;
}) {
  const id = cardId(messageId, address.e);
  const wanted = usePersonCard((s) => s.open === id);
  const [found, setFound] = useState<{ person: Person; failed: boolean } | null>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const popup = useRef<HTMLDivElement>(null);
  /** Set while something inside has a use for Escape first. */
  const inner = useRef<(() => void) | null>(null);
  const name = address.n || address.e;

  // It opens when everything is there, a few milliseconds later, so nothing
  // moves once it is on screen.
  useEffect(() => {
    if (!wanted) return;
    trigger.current?.scrollIntoView({ block: 'nearest' });
    let live = true;
    setFound(null);
    void notesSaved()
      .then(() => people.get(address.e))
      .then(
        (person) => live && setFound({ person, failed: false }),
        () => live && setFound({ person: unknown(address.e), failed: true }),
      );
    const release = pushSurface({ kind: 'native' });
    return () => {
      live = false;
      release();
    };
  }, [wanted, address.e]);
  useEffect(
    () => () => {
      if (usePersonCard.getState().open === id) usePersonCard.setState({ open: null });
    },
    [id],
  );

  const close = () => {
    // At once: the next key must not be typed into a note that is going away.
    if (popup.current?.contains(document.activeElement)) trigger.current?.focus({ preventScroll: true });
    usePersonCard.setState({ open: null });
  };
  return (
    <Popover.Root
      open={wanted && found != null}
      onOpenChange={(next, details) => {
        if (next) return usePersonCard.setState({ open: id });
        if (details.reason === 'escape-key' && inner.current) return inner.current();
        close();
      }}
    >
      <Popover.Trigger
        render={
          <button
            ref={trigger}
            type="button"
            className={`sift-person-name ${className}`}
            aria-label={`About ${name}`}
            title={withShortcut(`About ${name}`, 'i')}
          >
            {children}
          </button>
        }
      />
      <Popover.Portal>
        <Popover.Positioner
          side="bottom"
          align="start"
          sideOffset={6}
          collisionPadding={12}
          // It grows while an answer is written, and must not jump to another side then.
          collisionAvoidance={{ side: 'flip', align: 'shift', fallbackAxisSide: 'none' }}
          style={{ zIndex: 60 }}
        >
          <Popover.Popup
            ref={popup}
            className="sift-person"
            aria-label={`About ${name}`}
            // The card itself, so it is read out and no button looks chosen.
            initialFocus={popup}
          >
            {found && (
              <PersonCard
                key={found.person.email}
                name={address.n ?? ''}
                person={found.person}
                failed={found.failed}
                face={face}
                accountId={accountId}
                messageId={messageId}
                onClose={close}
                escape={inner}
              />
            )}
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}
