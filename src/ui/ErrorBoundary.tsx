import { Component, type ErrorInfo, type ReactNode } from 'react';
import { Button } from './Button';

interface Props {
  children: ReactNode;
  /** What broke, in the user's words: “This message”, “Settings”. */
  what: string;
  /** Closes the broken surface. Without it the only way on is a reload. */
  onClose?: () => void;
}

/**
 * Contain a crash to the surface it happened in. React removes the whole tree
 * when nothing catches an error, which used to leave a blank window.
 */
export class ErrorBoundary extends Component<Props, { error: Error | null }> {
  state = { error: null as Error | null };

  static getDerivedStateFromError(error: Error) {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error(`${this.props.what} crashed`, error, info.componentStack);
  }

  render() {
    const { error } = this.state;
    const { children, what, onClose } = this.props;
    if (!error) return children;
    return (
      <div className="sift-crash" role="alert">
        <h2>{what} stopped working</h2>
        <p>Your mail and saved drafts are safe.</p>
        <code>{error.message}</code>
        <div>
          {onClose && <Button onClick={onClose}>Close</Button>}
          <Button variant="primary" onClick={() => window.location.reload()}>
            Reload Sift
          </Button>
        </div>
      </div>
    );
  }
}
