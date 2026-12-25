import { useEffect, useState } from 'react';
import { api } from '../../app/ipc/commands';
import { useSetup } from '../../stores/setupStore';
import { StepAppPassword } from './StepAppPassword';
import { StepConnecting } from './StepConnecting';
import { StepEmail } from './StepEmail';
import { StepWelcome } from './StepWelcome';

const ORDER = ['welcome', 'email', 'app-password', 'connecting'] as const;

export function Wizard({
  onDone,
  onCancel,
}: {
  onDone: () => void;
  /** Only when there is a mailbox to go back to. */
  onCancel?: () => void;
}) {
  const step = useSetup((s) => s.step);
  const set = useSetup((s) => s.set);
  const [visible, setVisible] = useState(true);

  useEffect(() => {
    api
      .system_info()
      .then((info) => set({ oauthAvailable: info.oauth_available }))
      .catch(() => undefined);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    // 200ms cross-fade (opacity + 8px translate); instant under reduced motion.
    if (window.matchMedia?.('(prefers-reduced-motion: reduce)').matches) return;
    setVisible(false);
    const t = setTimeout(() => setVisible(true), 10);
    return () => clearTimeout(t);
  }, [step]);

  const at = ORDER.indexOf(step);

  return (
    <div className="sift-setup">
      {onCancel && (
        <button className="sift-text-btn" onClick={onCancel}>
          Cancel
        </button>
      )}
      <main data-entering={!visible || undefined}>
        {at > 0 && at < 3 && <p>Step {at} of 2</p>}
        {step === 'welcome' && <StepWelcome />}
        {step === 'email' && <StepEmail />}
        {step === 'app-password' && <StepAppPassword />}
        {step === 'connecting' && <StepConnecting onDone={onDone} />}
      </main>
    </div>
  );
}
