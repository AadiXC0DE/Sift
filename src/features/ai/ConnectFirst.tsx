import { Plug } from 'lucide-react';
import { useUi } from '../../stores/uiStore';
import { Button } from '../../ui/Button';

/** Shown where an AI feature was asked for before anything is connected. */
export function ConnectFirst({ to }: { to: string }) {
  return (
    <div className="sift-ai-connect">
      <span className="sift-ai-connect-mark" aria-hidden>
        <Plug size={20} strokeWidth={1.6} />
      </span>
      <p>
        Connect an AI you already have, such as ChatGPT or Claude, to {to}. Sift doesn’t charge for it and has
        no server in between.
      </p>
      <Button variant="primary" onClick={() => useUi.getState().openSettings('AI')}>
        Choose an AI
      </Button>
    </div>
  );
}
