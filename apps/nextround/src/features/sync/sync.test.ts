// @vitest-environment jsdom
import { QueryClient } from '@tanstack/react-query';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { FAVORITES_KEY } from '../exercises/favorites';
import { useExerciseFavorites } from '../exercises/favorites-store';
import { describeStatus, exchange, type SyncStatus, startSync, storageNote, useSync } from './sync';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(), isTauri: () => true }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));

const status: SyncStatus = {
  available: true,
  enabled: true,
  informed: true,
  paused: null,
  account: 'available',
  busy: false,
  error: null,
  syncedAt: 1_000_000,
  pending: 0,
  held: 0,
  replaced: 0,
};
const stars = (...ids: string[]) => JSON.stringify({ version: 1, ids });
const calls = (command: string) =>
  vi.mocked(invoke).mock.calls.filter(([name]) => name === command);
let client: QueryClient;
beforeEach(() => {
  client = new QueryClient();
  localStorage.clear();
  document.body.innerHTML = '';
  vi.mocked(invoke).mockReset();
  vi.mocked(listen).mockClear();
  useSync.setState({ status: null, error: null });
});
afterEach(() => vi.useRealTimers());

test('writes settings from another device and exchanges again to confirm them', async () => {
  localStorage.setItem(FAVORITES_KEY, stars('squat'));
  const refreshed = vi.spyOn(client, 'invalidateQueries');
  vi.mocked(invoke)
    .mockResolvedValueOnce({
      status,
      changed: ['history'],
      preferences: { [FAVORITES_KEY]: stars('squat', 'plank') },
    })
    .mockResolvedValueOnce({ status, changed: [], preferences: {} });
  await exchange(client);
  expect(useExerciseFavorites.getState().ids).toEqual(['squat', 'plank']);
  expect(calls('sync_exchange')[1][1]).toEqual({
    preferences: { [FAVORITES_KEY]: stars('squat', 'plank') },
    apply: true,
  });
  expect(refreshed).toHaveBeenCalledWith({ queryKey: ['workout-history'] });
});
test('a star changed during an exchange is not overwritten', async () => {
  vi.mocked(invoke)
    .mockImplementationOnce(async () => {
      localStorage.setItem(FAVORITES_KEY, stars('row'));
      return { status, changed: [], preferences: { [FAVORITES_KEY]: stars('plank') } };
    })
    .mockResolvedValueOnce({ status, changed: [], preferences: {} });
  await exchange(client);
  expect(localStorage.getItem(FAVORITES_KEY)).toBe(stars('row'));
  expect(calls('sync_exchange')).toHaveLength(2);
});
test('nothing changes under an open dialog, but local changes are still sent', async () => {
  document.body.innerHTML = '<dialog open></dialog>';
  vi.mocked(invoke).mockResolvedValue({ status, changed: [], preferences: {} });
  await exchange(client);
  expect(calls('sync_exchange')[0][1]).toMatchObject({ apply: false });
  document.body.innerHTML = '<dialog open class="dialog settings-dialog"></dialog>';
  await exchange(client);
  expect(calls('sync_exchange')[1][1]).toMatchObject({ apply: true });
});
test('requests during an exchange lead to one more, and errors are shown', async () => {
  vi.mocked(invoke).mockResolvedValue({ status, changed: [], preferences: {} });
  await Promise.all([exchange(client), exchange(client), exchange(client)]);
  expect(calls('sync_exchange').length).toBeLessThanOrEqual(2);
  vi.mocked(invoke).mockRejectedValueOnce('History unreadable');
  await exchange(client);
  expect(useSync.getState().error).toBe('History unreadable');
  await exchange(client);
  expect(useSync.getState().error).toBeNull();
});
test('builds without iCloud never exchange anything', async () => {
  vi.mocked(invoke).mockResolvedValue({ ...status, available: false });
  const stop = startSync(client);
  await vi.waitFor(() => expect(calls('sync_status')).toHaveLength(1));
  await Promise.resolve();
  expect(calls('sync_exchange')).toHaveLength(0);
  expect(listen).not.toHaveBeenCalled();
  stop();
});
test('an open app keeps looking for changes until it is stopped', async () => {
  vi.useFakeTimers();
  vi.mocked(invoke).mockImplementation(async (command) =>
    command === 'sync_status' ? status : { status, changed: [], preferences: {} },
  );
  const stop = startSync(client);
  await vi.advanceTimersByTimeAsync(61_000);
  expect(calls('sync_exchange').length).toBeGreaterThan(10);
  expect(calls('sync_now')).toHaveLength(2);
  stop();
  vi.mocked(invoke).mockClear();
  await vi.advanceTimersByTimeAsync(61_000);
  expect(invoke).not.toHaveBeenCalled();
});
test('the status names the most useful thing first', () => {
  const now = 1_000_000;
  expect(describeStatus(status, now)).toBe('Up to date.');
  expect(describeStatus({ ...status, pending: 1 }, now)).toBe('1 change is waiting to be sent.');
  expect(describeStatus({ ...status, pending: 2, busy: true }, now)).toBe('Syncing…');
  expect(describeStatus({ ...status, error: 'Full', account: 'none' }, now)).toContain(
    'not signed in',
  );
  expect(describeStatus({ ...status, error: 'Full', busy: true }, now)).toBe('Full');
  expect(describeStatus({ ...status, syncedAt: null }, now)).toContain('first sync');
  expect(describeStatus({ ...status, enabled: false }, now)).toBe('Sync is off.');
  expect(storageNote(true, 'Notes')).toBe('Notes sync through your iCloud account.');
  expect(storageNote(false, 'Notes')).toBe('Notes stay on this Mac.');
});
