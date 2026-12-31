import type { QueryClient } from '@tanstack/react-query';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { create } from 'zustand';
import { deviceName } from '@/native/platform';
import { FAVORITES_KEY } from '../exercises/favorites';
import { useExerciseFavorites } from '../exercises/favorites-store';
import { personalQueryKey } from '../exercises/library';
import { historyKey } from '../history/repository';
import { trainingKey } from '../sessions/repository';
import { EQUIPMENT_KEY } from '../settings/equipment-preferences';
import { useEquipment } from '../settings/equipment-store';

/** Mirrors `Status` in `src-tauri/src/cloud.rs`. */
export type SyncStatus = {
  available: boolean;
  enabled: boolean;
  informed: boolean;
  paused: 'account' | 'deleted' | null;
  account: 'unknown' | 'available' | 'restricted' | 'none' | 'unavailable';
  busy: boolean;
  error: string | null;
  syncedAt: number | null;
  pending: number;
  held: number;
  replaced: number;
};
type Preferences = Record<string, string>;
type Exchange = { status: SyncStatus; changed: string[]; preferences: Preferences };

export const useSync = create<{ status: SyncStatus | null; error: string | null }>(() => ({
  status: null,
  error: null,
}));

const queryKeys: Record<string, readonly unknown[]> = {
  templates: ['workout-templates'],
  history: historyKey,
  personal: personalQueryKey,
  training: trainingKey,
};
const preferenceKeys = [FAVORITES_KEY, EQUIPMENT_KEY];
function readPreferences(): Preferences {
  return Object.fromEntries(
    preferenceKeys.flatMap((key) => {
      const value = localStorage.getItem(key);
      return value === null ? [] : [[key, value]];
    }),
  );
}
/** Open dialogs show data that would otherwise change under the person's hands. */
const editing = () => !!document.querySelector('dialog[open]:not(.settings-dialog)');

let running: Promise<void> | undefined;
let again = false;
/** Hands local changes to iCloud sync and shows what arrived from other devices. */
export function exchange(client: QueryClient): Promise<void> {
  again = true;
  running ??= (async () => {
    try {
      while (again) {
        again = false;
        await exchangeOnce(client);
      }
    } finally {
      running = undefined;
    }
  })();
  return running;
}
async function exchangeOnce(client: QueryClient) {
  const preferences = readPreferences();
  let reply: Exchange | null;
  try {
    reply = await invoke<Exchange | null>('sync_exchange', { preferences, apply: !editing() });
  } catch (error) {
    useSync.setState({ error: String(error) });
    return;
  }
  if (!reply?.status) return;
  useSync.setState({ status: reply.status, error: null });
  for (const [key, value] of Object.entries(reply.preferences)) {
    // Changed here in the meantime: the next exchange combines both.
    if (localStorage.getItem(key) === (preferences[key] ?? null)) localStorage.setItem(key, value);
    again = true;
  }
  if (again) {
    useExerciseFavorites.getState().load();
    useEquipment.getState().load();
  }
  await Promise.all(
    reply.changed.map((name) => client.invalidateQueries({ queryKey: queryKeys[name] })),
  );
}

/** Local changes are cheap to detect, so this also catches ones that no screen reports. */
const EXCHANGE_INTERVAL = 5000;
/** Notifications of changes are not guaranteed to arrive, so an open app also asks. */
const FETCH_INTERVAL = 60_000;
export function startSync(client: QueryClient) {
  if (!isTauri()) return () => {};
  let disposed = false;
  let unlisten: (() => void) | undefined;
  let timers: ReturnType<typeof setInterval>[] = [];
  const fetchNow = () => void invoke('sync_now').catch(() => {});
  const visibility = () => {
    const visible = document.visibilityState === 'visible';
    // On the way out this sends what is left; on the way back it fetches.
    void exchange(client).then(fetchNow);
    timers.forEach(clearInterval);
    timers = visible
      ? [
          setInterval(() => void exchange(client), EXCHANGE_INTERVAL),
          setInterval(fetchNow, FETCH_INTERVAL),
        ]
      : [];
  };
  void invoke<SyncStatus | null>('sync_status')
    .then((status) => {
      // Builds without iCloud have nothing to do.
      if (disposed || !status?.available) return;
      useSync.setState({ status });
      document.addEventListener('visibilitychange', visibility);
      visibility();
      void listen('sync-changed', () => void exchange(client)).then((stop) => {
        if (disposed) stop();
        else unlisten = stop;
      });
    })
    .catch((error) => useSync.setState({ error: String(error) }));
  return () => {
    disposed = true;
    timers.forEach(clearInterval);
    document.removeEventListener('visibilitychange', visibility);
    unlisten?.();
  };
}

export async function setSyncEnabled(enabled: boolean, client: QueryClient) {
  useSync.setState({ status: await invoke<SyncStatus>('set_sync_enabled', { enabled }) });
  if (enabled) await exchange(client);
}

export const useSyncing = () => useSync((s) => !!s.status?.available && s.status.enabled);
export const storageNote = (syncing: boolean, what: string) =>
  syncing ? `${what} sync through your iCloud account.` : `${what} stay on this ${deviceName}.`;

/** One line for the current state. The most useful thing to know comes first. */
export function describeStatus(status: SyncStatus, now = Date.now()): string {
  if (!status.enabled) return 'Sync is off.';
  if (status.account === 'none')
    return `This ${deviceName} is not signed in to iCloud. Sign in in the system settings to start syncing.`;
  if (status.account === 'restricted')
    return `iCloud is not allowed on this ${deviceName}, for example by Screen Time or your organisation.`;
  if (status.error) return status.error;
  if (status.busy) return 'Syncing…';
  if (status.pending > 0)
    return `${status.pending} ${status.pending === 1 ? 'change is' : 'changes are'} waiting to be sent.`;
  if (status.syncedAt === null) return 'Waiting for the first sync.';
  if (now - status.syncedAt < 120_000) return 'Up to date.';
  return `Up to date. Last synced ${new Date(status.syncedAt).toLocaleString()}.`;
}
