import { useEffect, useRef, useState } from 'react';
import { api } from '../../app/ipc/commands';
import { readSiftError } from '../../lib/siftError';
import { useAccounts } from '../../stores/accountsStore';
import { Button } from '../../ui/Button';
import { Spinner } from '../../ui/Spinner';
import { Switch } from '../../ui/Switch';
import { CHATGPT_USAGE } from './AiError';
import { aiName, useAi } from './aiStore';
import { ChatGptMark } from './ChatGptMark';
import { ai, type AiConnection, type AiModel, type AiStatus } from './ipc';

const KEYS = [
  { value: 'anthropic', label: 'Anthropic', url: 'https://platform.claude.com/settings/keys' },
  { value: 'openai', label: 'OpenAI', url: 'https://platform.openai.com/api-keys' },
  { value: 'gemini', label: 'Google Gemini', url: 'https://aistudio.google.com/apikey' },
] as const;
const CLAUDE_CODE = 'https://claude.com/claude-code';
const HOW_IT_WORKS = 'https://github.com/AadiXC0DE/Sift/blob/main/docs/ai.md';

const openUrl = (url: string): void => void api.app_open_url(url).catch(() => {});

/** Settings → AI: choose whose AI Sift uses, and what it may see. */
export function AiSettings() {
  const status = useAi((s) => s.status);
  useEffect(() => {
    void useAi.getState().load();
  }, []);
  if (!status) return <Spinner />;
  return status.provider ? <Connected status={status} /> : <Choose status={status} />;
}

function Choose({ status }: { status: AiStatus }) {
  const [connecting, setConnecting] = useState<AiConnection['provider'] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [key, setKey] = useState('');
  const [keyFor, setKeyFor] = useState<(typeof KEYS)[number]['value']>('anthropic');
  const [address, setAddress] = useState('http://localhost:11434/v1');
  const id = useRef('');

  const connect = async (connection: AiConnection) => {
    setError(null);
    setConnecting(connection.provider);
    id.current = `connect-${Date.now()}`;
    try {
      useAi.getState().apply(await ai.connect(id.current, connection));
    } catch (e) {
      const { code, message } = readSiftError(e);
      if (code !== 'ai_cancelled') setError(message);
      setConnecting(null);
    }
  };
  const cancel = () => void ai.cancel(id.current).catch(() => {});
  // Leaving the page gives up on a sign-in that is still open in the browser.
  useEffect(() => () => void (id.current && ai.cancel(id.current).catch(() => {})), []);

  const busy = connecting !== null;
  const keySource = KEYS.find((k) => k.value === keyFor)!;
  return (
    <div className="sift-ai-settings">
      <p>
        Use an AI you already have to summarize, draft and find mail. Sift sends it only what you ask about,
        straight from this computer.{' '}
        <button className="sift-link" onClick={() => openUrl(HOW_IT_WORKS)}>
          How it works
        </button>
      </p>
      {error && <p role="alert">{error}</p>}

      <section>
        <div>
          <h3>ChatGPT</h3>
          <p>
            {connecting === 'chatgpt'
              ? 'Finish signing in in your browser.'
              : 'Uses your ChatGPT plan, with its limits.'}
          </p>
          {status.chatgptAccount && !busy && (
            <button
              className="sift-link"
              onClick={() => void connect({ provider: 'chatgpt', anotherAccount: true })}
            >
              Use another account than {status.chatgptAccount}
            </button>
          )}
        </div>
        {connecting === 'chatgpt' ? (
          <Button onClick={cancel}>Cancel</Button>
        ) : (
          <button
            className="sift-chatgpt-btn"
            disabled={busy}
            onClick={() => void connect({ provider: 'chatgpt' })}
          >
            <ChatGptMark /> Continue with ChatGPT
          </button>
        )}
      </section>

      <section>
        <div>
          <h3>Claude</h3>
          <p>
            {status.hasClaudeCode
              ? 'Uses your Claude plan through Claude Code on this computer.'
              : 'Uses your Claude plan through Claude Code, which isn’t installed yet.'}
          </p>
        </div>
        {status.hasClaudeCode ? (
          <Button disabled={busy} onClick={() => void connect({ provider: 'claude_code' })}>
            {connecting === 'claude_code' ? 'Checking…' : 'Connect'}
          </Button>
        ) : (
          <Button onClick={() => openUrl(CLAUDE_CODE)}>Get Claude Code</Button>
        )}
      </section>

      <section>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void connect({ provider: keyFor, apiKey: key });
          }}
        >
          <h3>API key</h3>
          <p>
            Billed by use.{' '}
            <button type="button" className="sift-link" onClick={() => openUrl(keySource.url)}>
              Get a key from {keySource.label}
            </button>
          </p>
          <div>
            <select
              className="sift-select"
              aria-label="Company"
              value={keyFor}
              onChange={(e) => setKeyFor(e.target.value as typeof keyFor)}
            >
              {KEYS.map((k) => (
                <option key={k.value} value={k.value}>
                  {k.label}
                </option>
              ))}
            </select>
            <input
              className="sift-field"
              type="password"
              autoComplete="off"
              spellCheck={false}
              aria-label="API key"
              placeholder="Paste your key"
              value={key}
              onChange={(e) => setKey(e.target.value)}
            />
            <Button type="submit" disabled={busy || !key.trim()}>
              {connecting === keyFor ? 'Checking…' : 'Connect'}
            </Button>
          </div>
        </form>
      </section>

      <section>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void connect({ provider: 'local', baseUrl: address });
          }}
        >
          <h3>Local model</h3>
          <p>Ollama, LM Studio or another program. Your mail stays on this computer.</p>
          <div>
            <input
              className="sift-field"
              aria-label="Address of the local model"
              spellCheck={false}
              value={address}
              onChange={(e) => setAddress(e.target.value)}
            />
            <Button type="submit" disabled={busy || !address.trim()}>
              {connecting === 'local' ? 'Checking…' : 'Connect'}
            </Button>
          </div>
        </form>
      </section>
    </div>
  );
}

const HOW: Record<NonNullable<AiStatus['provider']>, string> = {
  chatgpt: 'Using ChatGPT plan',
  claude_code: 'Using your Claude plan through Claude Code',
  anthropic: 'Using your Anthropic API key',
  openai: 'Using your OpenAI API key',
  gemini: 'Using your Gemini API key',
  local: 'Using a model on this computer',
};

function Connected({ status }: { status: AiStatus }) {
  const provider = status.provider!;
  const accounts = useAccounts((s) => s.accounts);
  const [models, setModels] = useState<AiModel[]>([]);
  const [style, setStyle] = useState(status.style);
  const [note, setNote] = useState<string | null>(null);
  const { apply } = useAi.getState();

  useEffect(() => {
    let live = true;
    ai.models()
      .then((list) => live && setModels(list))
      .catch((e) => live && setNote(readSiftError(e).message));
    return () => {
      live = false;
    };
  }, [provider]);

  const update = async (change: Parameters<typeof ai.update>[0]) => {
    try {
      apply(await ai.update(change));
    } catch (e) {
      setNote(readSiftError(e).message);
    }
  };
  const disconnect = async () => {
    try {
      const { status: next, confirmed } = await ai.disconnect();
      if (!confirmed) openUrl('https://chatgpt.com/#settings');
      apply(next);
    } catch (e) {
      setNote(readSiftError(e).message);
    }
  };
  // A model that is no longer offered still shows as the current choice.
  const options = models.some((m) => m.id === status.model)
    ? models
    : [{ id: status.model, name: status.model }, ...models];

  return (
    <div className="sift-ai-settings">
      <section>
        <div>
          <h3>{aiName(provider) === 'your local model' ? 'Local model' : aiName(provider)}</h3>
          <p>
            {HOW[provider]}
            {(status.account || status.baseUrl) && `: ${status.account || status.baseUrl}`}
          </p>
          {provider === 'chatgpt' && (
            <button className="sift-link" onClick={() => openUrl(CHATGPT_USAGE)}>
              Manage usage
            </button>
          )}
        </div>
        <Button onClick={() => void disconnect()}>Disconnect</Button>
      </section>
      {note && <p role="alert">{note}</p>}

      <label className="sift-setting">
        <span>Model</span>
        <select
          className="sift-select"
          value={status.model}
          onChange={(e) => void update({ model: e.target.value })}
        >
          {options.map((m) => (
            <option key={m.id} value={m.id}>
              {m.name}
            </option>
          ))}
        </select>
      </label>

      <label className="sift-ai-style">
        How you write
        <small>Used for drafts, next to your earlier mail to the same person.</small>
        <textarea
          className="sift-field"
          rows={3}
          maxLength={1000}
          value={style}
          onChange={(e) => setStyle(e.target.value)}
          onBlur={() => style !== status.style && void update({ style })}
          placeholder="Short and direct. I start with “Hey” and end with just my name."
        />
      </label>

      <div className="sift-ai-style">
        Mail it may read
        <small>Nothing from an account that is off is ever sent to an AI.</small>
      </div>
      {accounts.map((a) => (
        <div key={a.id} className="sift-setting">
          <span>{a.email}</span>
          <Switch
            checked={!status.excludedAccounts.includes(a.id)}
            ariaLabel={`Use AI with ${a.email}`}
            onChange={(on) =>
              void update({
                excludedAccounts: on
                  ? status.excludedAccounts.filter((id) => id !== a.id)
                  : [...status.excludedAccounts, a.id],
              })
            }
          />
        </div>
      ))}

      <p>
        Nothing is sent until you ask for a summary, a draft or an answer, and nothing is ever sent as mail
        for you.{' '}
        <button className="sift-link" onClick={() => openUrl(HOW_IT_WORKS)}>
          What is sent
        </button>
      </p>
    </div>
  );
}
