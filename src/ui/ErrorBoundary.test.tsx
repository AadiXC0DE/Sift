import { fireEvent, render, screen } from '@testing-library/react';
import { expect, it, vi } from 'vitest';
import { ErrorBoundary } from './ErrorBoundary';

it('contains a crash, says what broke and can close it', () => {
  const log = vi.spyOn(console, 'error').mockImplementation(() => {});
  const Broken = () => {
    throw new Error('boom');
  };
  const onClose = vi.fn();
  render(
    <>
      <p>inbox</p>
      <ErrorBoundary what="This message" onClose={onClose}>
        <Broken />
      </ErrorBoundary>
    </>,
  );
  expect(screen.getByText('inbox')).toBeInTheDocument();
  expect(screen.getByRole('alert')).toHaveTextContent('This message stopped working');
  fireEvent.click(screen.getByRole('button', { name: 'Close' }));
  expect(onClose).toHaveBeenCalled();
  log.mockRestore();
});
