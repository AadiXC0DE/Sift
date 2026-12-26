import { useMemo, useState } from 'react';
import { X } from 'lucide-react';
import type { OwnAction, OwnStep } from '../../app/ipc/types';
import { KeyCapture } from '../../keymap/KeyCapture';
import { useKeymapStore } from '../../keymap/keymapStore';
import { useAccounts } from '../../stores/accountsStore';
import { useLabels } from '../../stores/labelsStore';
import { useSettings } from '../../stores/settingsStore';
import { Button } from '../../ui/Button';
import { IconButton } from '../../ui/IconButton';
import type { StepKind } from '../actions/steps';
import { describeAction, keyId, problem, readActions, STEP_NAMES } from './ownActions';
import '../../styles/own-actions.css';

/** Settings → Actions: several steps under one name and one key. */
export function ActionsPanel() {
  const stored = useSettings((s) => s.settings.customActions);
  const actions = useMemo(() => readActions(stored), [stored]);
  const [editing, setEditing] = useState<OwnAction | null>(null);
  if (editing) return <ActionEditor action={editing} all={actions} onDone={() => setEditing(null)} />;
  return (
    <div className="sift-form">
      <p>
        One key for several steps, and one undo for all of them. They are also in the command palette and in
        the menu of a conversation. An action can’t send or delete for good.
      </p>
      {actions.length > 0 && (
        <ul className="sift-own-actions">
          {actions.map((a) => (
            <li key={a.id}>
              <button onClick={() => setEditing(a)}>
                <b>{a.name}</b>
                <span>{describeAction(a)}</span>
              </button>
              <KeyCapture id={keyId(a.id)} title={a.name} />
            </li>
          ))}
        </ul>
      )}
      <div>
        <Button
          onClick={() => setEditing({ id: '', name: '', steps: [{ what: 'label', label: '', when: '' }] })}
        >
          New action
        </Button>
      </div>
    </div>
  );
}

function ActionEditor({ action, all, onDone }: { action: OwnAction; all: OwnAction[]; onDone: () => void }) {
  const [name, setName] = useState(action.name);
  const [steps, setSteps] = useState(action.steps);
  const [error, setError] = useState<string | null>(null);
  const labels = useLabelNames();
  const others = all.filter((a) => a.id !== action.id);
  const save = (next: OwnAction[]) => {
    void useSettings.getState().set({ customActions: next });
    onDone();
  };
  const change = (at: number, next: Partial<OwnStep>) => {
    setError(null);
    setSteps((s) => s.map((step, i) => (i === at ? { ...step, ...next } : step)));
  };
  return (
    <form
      className="sift-form"
      onSubmit={(e) => {
        e.preventDefault();
        const next = { id: action.id || crypto.randomUUID().slice(0, 8), name: name.trim(), steps };
        const wrong = problem(next, others);
        if (wrong) return setError(wrong);
        save(action.id ? all.map((a) => (a.id === action.id ? next : a)) : [...all, next]);
      }}
    >
      <label>
        Name
        <input
          className="sift-field"
          autoFocus
          maxLength={40}
          value={name}
          placeholder="To the accountant"
          onChange={(e) => {
            setName(e.target.value);
            setError(null);
          }}
        />
      </label>
      <fieldset className="sift-own-steps">
        <legend>Steps</legend>
        {steps.map((step, i) => (
          <div key={i}>
            <select
              className="sift-select"
              aria-label={`Step ${i + 1}`}
              value={step.what}
              onChange={(e) => change(i, { what: e.target.value as StepKind })}
            >
              {Object.entries(STEP_NAMES).map(([what, title]) => (
                <option key={what} value={what}>
                  {title}
                </option>
              ))}
            </select>
            {(step.what === 'label' || step.what === 'unlabel') && (
              <select
                className="sift-select"
                aria-label={`Label for step ${i + 1}`}
                value={step.label}
                onChange={(e) => change(i, { label: e.target.value })}
              >
                <option value="">Choose a label</option>
                {/* A label that was renamed or deleted still shows as what it was. */}
                {[...new Set([...labels, ...(step.label ? [step.label] : [])])].map((l) => (
                  <option key={l}>{l}</option>
                ))}
              </select>
            )}
            {step.what === 'snooze' && (
              <input
                className="sift-field"
                aria-label={`Time for step ${i + 1}`}
                value={step.when}
                placeholder="tomorrow, monday 9am, 2 weeks"
                onChange={(e) => change(i, { when: e.target.value })}
              />
            )}
            <IconButton
              type="button"
              size="sm"
              tip={`Remove step ${i + 1}`}
              onClick={() => setSteps((s) => s.filter((_, at) => at !== i))}
            >
              <X size={14} />
            </IconButton>
          </div>
        ))}
        <Button
          type="button"
          size="sm"
          onClick={() =>
            setSteps((s) => [...s, { what: s.length ? 'archive' : 'label', label: '', when: '' }])
          }
        >
          Add step
        </Button>
      </fieldset>
      {error && <p role="alert">{error}</p>}
      <div>
        {action.id && (
          <Button
            type="button"
            variant="ghost"
            onClick={() => {
              void useKeymapStore.getState().reset(keyId(action.id));
              save(others);
            }}
          >
            Delete
          </Button>
        )}
        <span />
        <Button type="button" onClick={onDone}>
          Cancel
        </Button>
        <Button type="submit" variant="primary">
          Save action
        </Button>
      </div>
    </form>
  );
}

/** The names of all labels the user made, each once. */
function useLabelNames(): string[] {
  const labels = useLabels((s) => s.labels);
  const accounts = useAccounts((s) => s.accounts);
  useMemo(() => useLabels.getState().ensure(accounts.map((a) => a.id)), [accounts]);
  return useMemo(
    () =>
      [
        ...new Set(
          Object.values(labels)
            .filter((l) => l.kind === 'user' && l.visible)
            .map((l) => l.name),
        ),
      ].sort((a, b) => a.localeCompare(b)),
    [labels],
  );
}
