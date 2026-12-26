import { describe, expect, it } from 'vitest';
import type { OwnAction, OwnStep } from '../../app/ipc/types';
import { describeAction, leaves, problem, readActions, stepsNow } from './ownActions';

const step = (what: OwnStep['what'], label = '', when = ''): OwnStep => ({ what, label, when });
const action = (name: string, ...steps: OwnStep[]): OwnAction => ({ id: name, name, steps });

describe('own actions', () => {
  it('says what is missing in a sentence', () => {
    const good = action('Paperless', step('label', 'Paperless'), step('markRead'), step('archive'));
    expect(problem(good, [])).toBeNull();
    expect(problem(action(' ', step('star')), [])).toMatch(/name/);
    expect(problem(good, [action('paperless', step('star'))])).toMatch(/already/);
    expect(problem(action('A'), [])).toMatch(/step/);
    expect(problem(action('A', step('label')), [])).toMatch(/label/);
    expect(problem(action('A', step('snooze', '', 'some day')), [])).toMatch(/some day/);
    expect(problem(action('A', step('archive'), step('trash')), [])).toMatch(/exclude/);
  });

  it('keeps nothing it does not know, whoever wrote the settings', () => {
    const stored = [
      { id: '1', name: 'Send it', steps: [{ what: 'send' }] },
      { id: '2', name: 'Gone for good', steps: [{ what: 'deleteForever' }, { what: 'archive' }] },
      { id: 3, name: 'No id', steps: [{ what: 'star' }] },
      null,
      'text',
      action('Star', step('star')),
    ];
    const read = readActions(stored);
    expect(read.map((a) => a.name)).toEqual(['Gone for good', 'Star']);
    expect(read[0].steps).toEqual([step('archive')]);
    expect(readActions('nonsense')).toEqual([]);
  });

  it('describes itself and works out the time each time', () => {
    const later = action('Later', step('label', 'Travel'), step('markRead'), step('snooze', '', 'tomorrow'));
    expect(describeAction(later)).toBe('Add Travel, mark as read, snooze until tomorrow');
    expect(leaves(later)).toBe('snooze');
    expect(stepsNow(later)[2].until).toBeGreaterThan(Date.now());
  });
});
