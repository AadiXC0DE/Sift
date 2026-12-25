import { platformWords } from '../../lib/platform';
import React, { useEffect, useRef, useState } from 'react';
import { api } from '../../app/ipc/commands';
import { useSetup } from '../../stores/setupStore';
import { Button } from '../../ui/Button';

const card: React.CSSProperties = {
  width: 440,
  textAlign: 'center',
  display: 'flex',
  flexDirection: 'column',
  gap: 12,
};

export function StepWelcome() {
  const set = useSetup((s) => s.set);
  const oauthAvailable = useSetup((s) => s.oauthAvailable);
  const firstBtn = useRef<HTMLButtonElement>(null);
  const [googleError, setGoogleError] = useState<string | null>(null);
  useEffect(() => {
    firstBtn.current?.focus();
  }, []);
  return (
    <div style={card}>
      <div style={{ fontSize: 28, fontWeight: 700, letterSpacing: '-0.02em', color: 'var(--fg)' }}>Sift</div>
      <div style={{ fontSize: 14, color: 'var(--fg-2)' }}>Fast, quiet email for Gmail.</div>
      <Button
        ref={firstBtn}
        variant="primary"
        onClick={() => set({ step: 'email' })}
        onKeyDown={(e) => {
          if (e.key === 'Enter') set({ step: 'email' });
        }}
        style={{ height: 36, fontSize: 14, fontWeight: 600, width: '100%' }}
      >
        Connect your Gmail
      </Button>
      {oauthAvailable && (
        <Button
          variant="ghost"
          onClick={() => {
            setGoogleError(null);
            api
              .accounts_add_google()
              .then(() => set({ step: 'connecting', progress: 'syncing' }))
              .catch(() =>
                setGoogleError(
                  "Google sign-in isn't available right now. Use an app password instead; it takes about two minutes.",
                ),
              );
          }}
        >
          Sign in with Google instead
        </Button>
      )}
      {googleError && <div style={{ fontSize: 12.5, color: 'var(--danger)' }}>{googleError}</div>}
      <div style={{ fontSize: 12, color: 'var(--fg-3)' }}>
        Works with Gmail and Google Workspace. Your mail stays on this {platformWords().device}.
      </div>
    </div>
  );
}
