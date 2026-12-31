import { useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { Dialog } from '@/components/dialog';
import { Button } from '@/components/ui/button';
import { setSyncEnabled, useSync } from './sync';

/** Shown once, on new installations and after the update that adds sync. Nothing is sent before. */
export function SyncNotice() {
  const client = useQueryClient();
  const status = useSync((s) => s.status);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  if (!status?.available || status.informed) return null;
  const choose = async (enabled: boolean) => {
    setBusy(true);
    setError('');
    try {
      await setSyncEnabled(enabled, client);
    } catch (error) {
      setError(`Your choice could not be saved: ${String(error)}`);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog
      title="Your workouts, on all your devices"
      className="sync-notice"
      onClose={() => {
        if (!busy) void choose(true);
      }}
    >
      <p>
        NextRound now syncs through your own iCloud account. Workouts, collections, sessions,
        results with their notes, personal exercises, favourites and equipment appear on every Mac,
        iPhone and iPad where you use NextRound with the same Apple Account.
      </p>
      <p>
        There is nothing to sign up for, and we cannot see your data. A workout in progress stays on
        this device. You can turn sync off now, or later in Settings under iCloud.
      </p>
      {error && <p role="alert">{error}</p>}
      <div className="dialog-actions">
        <Button variant="ghost" disabled={busy} onClick={() => void choose(false)}>
          Turn off sync
        </Button>
        <Button disabled={busy} onClick={() => void choose(true)}>
          Continue
        </Button>
      </div>
    </Dialog>
  );
}
