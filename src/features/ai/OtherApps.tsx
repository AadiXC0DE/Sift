import { useEffect, useState } from 'react';
import { readSiftError } from '../../lib/siftError';
import { formatMessageDate } from '../../lib/dates';
import { Button } from '../../ui/Button';
import { Switch } from '../../ui/Switch';
import { mcp, type McpStatus } from './ipc';

/** How the common apps are told about Sift. The rest take the bare command. */
const setup = (program: string) => [
  { app: 'Claude Code', command: `claude mcp add --scope user sift -- "${program}" mcp` },
  { app: 'Codex', command: `codex mcp add sift -- "${program}" mcp` },
  { app: 'Other apps', command: `"${program}" mcp` },
];

/** Settings → AI: let AI apps on this computer use the mail in Sift. */
export function OtherApps() {
  const [status, setStatus] = useState<McpStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState<string | null>(null);

  const load = (request: Promise<McpStatus>) =>
    request.then(setStatus, (e) => setError(readSiftError(e).message));
  useEffect(() => void load(mcp.status()), []);

  const copy = async (app: string, command: string) => {
    try {
      await navigator.clipboard.writeText(command);
      setCopied(app);
    } catch {
      setError('Couldn’t copy that. Select the command and copy it yourself.');
    }
  };

  return (
    <div className="sift-ai-apps">
      <div className="sift-setting">
        <span id="ai-other-apps">Let other AI apps use Sift</span>
        <Switch
          checked={status?.allowed ?? false}
          ariaLabel="Let other AI apps use Sift"
          onChange={(on) => void load(mcp.allow(on))}
        />
      </div>
      <p>
        Claude Code, Codex and similar apps on this computer can then search your mail and save drafts. They
        can’t send, delete or change anything. What they read goes to the AI they use.
      </p>
      {error && <p role="alert">{error}</p>}
      {status?.allowed && (
        <>
          <p>Run the command for your app once in a terminal.</p>
          <dl>
            {setup(status.program).map(({ app, command }) => (
              <div key={app}>
                <dt>{app}</dt>
                <dd>
                  <code>{command}</code>
                </dd>
                <Button size="sm" aria-label={`Copy for ${app}`} onClick={() => void copy(app, command)}>
                  {copied === app ? 'Copied' : 'Copy'}
                </Button>
              </div>
            ))}
          </dl>
          {status.lastUse && (
            <p>
              Last used by {status.lastUse.app || 'an app'}, {formatMessageDate(status.lastUse.at)}.
            </p>
          )}
        </>
      )}
    </div>
  );
}
