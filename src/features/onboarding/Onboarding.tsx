import { useEffect } from 'react';
import { useAccounts } from '../../stores/accountsStore';
import { useSetup } from '../../stores/setupStore';
import { Wizard } from './Wizard';

export function Onboarding({ force = false, onClose }: { force?: boolean; onClose?: () => void }) {
  const accounts = useAccounts((s) => s.accounts);
  const refresh = useAccounts((s) => s.refresh);
  const reset = useSetup((s) => s.reset);

  useEffect(() => {
    void refresh();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (accounts.length > 0 && !force) reset();
  }, [accounts.length, force, reset]);

  if (accounts.length > 0 && !force) return null;
  return (
    <Wizard
      onCancel={accounts.length > 0 ? onClose : undefined}
      onDone={() => {
        void refresh();
        onClose?.();
      }}
    />
  );
}
