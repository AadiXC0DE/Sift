import { useSettings } from '../../stores/settingsStore';
import { Switch } from '../../ui/Switch';
import { useFaces } from './store';

/** Settings, Appearance: logos of organizations, on or off. */
export function LogosRow() {
  const on = useSettings((s) => s.settings.showLogos);
  const imagesLoad = useSettings((s) => s.settings.remoteContentMode === 'allow');
  const set = useSettings((s) => s.set);
  const change = (next: boolean) => {
    if (!next) useFaces.getState().forget();
    void set({ showLogos: next });
  };
  return (
    <div className="sift-setting">
      <span>
        Show logos
        <small>
          {imagesLoad || !on
            ? 'Fetched from each company’s own website once you know the sender. Off deletes them.'
            : 'No new ones come while remote images don’t always load. See Privacy.'}
        </small>
      </span>
      <Switch checked={on} onChange={change} ariaLabel="Show logos" />
    </div>
  );
}
