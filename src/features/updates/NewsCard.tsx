import { Files, MousePointerClick, Sunrise, X } from 'lucide-react';
import { api } from '../../app/ipc/commands';
import { useUi } from '../../stores/uiStore';
import { useView } from '../../stores/viewStore';
import '../../styles/news.css';

const CHANGES = 'https://www.usesift.xyz/changelog';

/** Once after an update: what is worth a try. In the sidebar, over nothing. */
export function News({ onClose }: { onClose: () => void }) {
  const showToday = () => {
    useUi.getState().setUtility(null);
    useView.getState().closeReader();
  };
  return (
    <section className="sift-news" aria-labelledby="sift-news-title">
      <header>
        <h2 id="sift-news-title">New in 2.5</h2>
        <button aria-label="Close what is new" onClick={onClose}>
          <X size={14} />
        </button>
      </header>
      <button onClick={showToday}>
        <Sunrise size={15} strokeWidth={1.7} /> Your day at a glance
      </button>
      <button onClick={() => useUi.getState().setUtility('files')}>
        <Files size={15} strokeWidth={1.7} /> Every file in one place
      </button>
      <p>
        <MousePointerClick size={15} strokeWidth={1.7} /> Right-click any mail
      </p>
      <button className="sift-link" onClick={() => void api.app_open_url(CHANGES).catch(() => {})}>
        All changes
      </button>
    </section>
  );
}
