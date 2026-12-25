import { platformWords } from '../../lib/platform';
import { useState } from 'react';
import { api } from '../../app/ipc/commands';
import { useSetup } from '../../stores/setupStore';
import { Button } from '../../ui/Button';

export function StepWelcome() {
  const set = useSetup((s) => s.set);
  const oauthAvailable = useSetup((s) => s.oauthAvailable);
  const [googleError, setGoogleError] = useState<string | null>(null);
  return (
    <>
      <img src="/logo.png" width={56} height={56} alt="" style={{ marginLeft: -6 }} />
      <h1>Welcome to Sift</h1>
      <p>
        Your Gmail in a fast app of its own. Your mail is kept on this {platformWords().device}, with no Sift
        server in between.
      </p>
      <Button variant="primary" onClick={() => set({ step: 'email' })}>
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
      {googleError && <p role="alert">{googleError}</p>}
      <small>Works with Gmail and Google Workspace.</small>
    </>
  );
}
