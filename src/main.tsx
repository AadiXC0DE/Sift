import React from 'react';
import ReactDOM from 'react-dom/client';
import { App } from './app/App';
import { Providers } from './app/providers';
import { ErrorBoundary } from './ui/ErrorBoundary';
import './styles/tokens.css';
import './styles/base.css';
import './styles/shell.css';
import './styles/mail.css';
import './styles/labels.css';
import './styles/ai.css';
import './styles/for-you.css';
import './styles/calendar.css';
import './styles/cleanup.css';
import './styles/people.css';
import './styles/prepared.css';
import './styles/faces.css';
import './styles/at-hand.css';

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <ErrorBoundary what="Sift">
      <Providers>
        <App />
      </Providers>
    </ErrorBoundary>
  </React.StrictMode>,
);

// Fade the launch splash once React has painted the shell. The CSS also
// follows the OS appearance so dark mode never flashes white.
const splash = document.getElementById('sift-splash');
if (splash) {
  requestAnimationFrame(() => {
    splash.classList.add('hide');
    window.setTimeout(() => splash.remove(), 240);
  });
}
