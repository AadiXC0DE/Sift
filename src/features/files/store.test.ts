import { expect, it, vi } from 'vitest';
import { listFiles } from './ipc';
import { loadFiles, useFiles } from './store';

vi.mock('./ipc', async (real) => ({ ...(await real<typeof import('./ipc')>()), listFiles: vi.fn() }));

it('a list without files looks again when mail comes in', async () => {
  vi.mocked(listFiles).mockResolvedValueOnce({ files: [], more: false });
  await loadFiles(['a']);
  expect(useFiles.getState().files).toEqual([]);

  const file = { attachmentId: 'f', messageId: 'm', accountId: 'a', at: 1 } as never;
  vi.mocked(listFiles).mockResolvedValueOnce({ files: [file], more: false });
  await loadFiles(['a'], useFiles.getState().files?.length);
  expect(useFiles.getState().files).toHaveLength(1);
});
