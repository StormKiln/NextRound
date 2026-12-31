import { useQueryClient } from '@tanstack/react-query';
import { invoke } from '@tauri-apps/api/core';
import { useState } from 'react';
import { Dialog } from '@/components/dialog';
import { Button } from '@/components/ui/button';
import { deviceName } from '@/native/platform';
import { saveJson } from '../sessions/files';
import { describeStatus, exchange, type SyncStatus, setSyncEnabled, useSync } from './sync';

export function SyncSettings() {
  const client = useQueryClient();
  const { status, error: failure } = useSync();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [deleting, setDeleting] = useState(false);
  const run = async (action: () => Promise<unknown>) => {
    setBusy(true);
    setError('');
    try {
      await action();
      return true;
    } catch (error) {
      setError(String(error));
      return false;
    } finally {
      setBusy(false);
    }
  };
  if (!status?.available)
    return (
      <>
        <h3>iCloud</h3>
        <p>
          iCloud sync is not available in this version of NextRound. Your data stays on this{' '}
          {deviceName}.
        </p>
        <p className="muted">Use Backup to move your data to another device.</p>
      </>
    );
  return (
    <>
      <h3>iCloud</h3>
      <p>
        Keep workouts, collections, sessions, results, notes, personal exercises, favourites and
        equipment the same on every device that uses your Apple Account.
      </p>
      <div className="settings-group">
        <label>
          Sync with iCloud
          <input
            type="checkbox"
            checked={status.enabled}
            disabled={busy}
            onChange={(event) => {
              const enabled = event.target.checked;
              void run(() => setSyncEnabled(enabled, client));
            }}
          />
        </label>
      </div>
      {status.paused === 'account' && (
        <p role="status">
          A different iCloud account was signed in, so sync was turned off. Your data is still on
          this {deviceName}. Turn sync on to combine it with the data in the new account.
        </p>
      )}
      {status.paused === 'deleted' && (
        <p role="status">
          The NextRound data in iCloud was deleted, so sync was turned off. Your data is still on
          this {deviceName}. Turn sync on to upload it again.
        </p>
      )}
      {status.enabled && (
        <>
          <p role="status">{failure ?? describeStatus(status)}</p>
          <Button
            variant="secondary"
            disabled={busy}
            onClick={() =>
              void run(async () => {
                await exchange(client);
                await invoke('sync_now');
              })
            }
          >
            Sync now
          </Button>
        </>
      )}
      {status.held > 0 && (
        <p>
          {status.held} {status.held === 1 ? 'item' : 'items'} in iCloud cannot be read by this
          version of NextRound and {status.held === 1 ? 'was' : 'were'} left unchanged. Updating the
          app on this {deviceName} usually helps.
        </p>
      )}
      {status.replaced > 0 && (
        <>
          <p>
            When the same item is changed on two devices, NextRound combines the changes or keeps a
            copy. Where neither was possible, the replaced version is kept here.
          </p>
          <Button
            variant="secondary"
            disabled={busy}
            onClick={() =>
              void run(async () =>
                saveJson(
                  JSON.stringify(await invoke('replaced_versions'), null, 2),
                  'NextRound-replaced-versions.json',
                ),
              )
            }
          >
            Save replaced versions
          </Button>
        </>
      )}
      <p className="muted">
        Turning sync off keeps your data on this {deviceName} and in iCloud. A workout in progress
        and window, update and notification settings are never synced.
      </p>
      <Button variant="ghost" disabled={busy} onClick={() => setDeleting(true)}>
        Delete data from iCloud…
      </Button>
      {error && !deleting && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      {deleting && (
        <Dialog
          title="Delete NextRound data from iCloud?"
          onClose={() => {
            if (!busy) setDeleting(false);
          }}
        >
          <p>
            This removes your NextRound data from iCloud and turns sync off on all your devices.
            Every device keeps the data it has now.
          </p>
          {error && <p role="alert">{error}</p>}
          <div className="dialog-actions">
            <Button variant="ghost" disabled={busy} onClick={() => setDeleting(false)}>
              Cancel
            </Button>
            <Button
              variant="destructive"
              disabled={busy}
              onClick={async () => {
                const done = await run(async () =>
                  useSync.setState({ status: await invoke<SyncStatus>('delete_synced_data') }),
                );
                if (done) setDeleting(false);
              }}
            >
              Delete from iCloud
            </Button>
          </div>
        </Dialog>
      )}
    </>
  );
}
