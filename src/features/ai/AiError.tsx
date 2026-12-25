import { api } from '../../app/ipc/commands';
import type { SiftError } from '../../lib/siftError';
import { useUi } from '../../stores/uiStore';

export const CHATGPT_USAGE = 'https://chatgpt.com/settings/usage';

/** What went wrong in one sentence, and the one thing that helps. */
export function AiError({ error, onRetry }: { error: SiftError; onRetry: () => void }) {
  const action =
    error.code === 'ai_plan_limit'
      ? { label: 'Manage usage', run: () => void api.app_open_url(CHATGPT_USAGE) }
      : // Nothing in the settings would change what was asked for.
        (error.code === 'ai_failed' || error.code === 'ai_unusable') &&
          !/settings/i.test(error.message) &&
          !error.retryable
        ? null
        : error.retryable
          ? { label: 'Try again', run: onRetry }
          : { label: 'AI settings', run: () => useUi.getState().openSettings('AI') };
  return (
    <p className="sift-ai-error" role="alert">
      {error.message}{' '}
      {action && (
        <button className="sift-link" onClick={action.run}>
          {action.label}
        </button>
      )}
    </p>
  );
}
