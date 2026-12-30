import { invoke } from '@tauri-apps/api/core';
import { useEffect, useState } from 'react';
import { Button } from '@/components/ui/button';
import { native } from '@/native/adapter';

interface Status {
  enabled: boolean;
  allowed: boolean;
}
export function BackgroundAlerts() {
  const [status, setStatus] = useState<Status | null>(null);
  const [saving, setSaving] = useState(false);
  const [refused, setRefused] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!native) return;
    let disposed = false;
    const read = () => {
      if (document.visibilityState === 'hidden') return;
      void invoke<Status>('background_alerts')
        .then((value) => {
          if (disposed) return;
          setStatus(value);
          if (value.allowed) setRefused(false);
        })
        .catch((error) => !disposed && setError(String(error)));
    };
    read();
    // Permission may have changed in the Settings app.
    document.addEventListener('visibilitychange', read);
    return () => {
      disposed = true;
      document.removeEventListener('visibilitychange', read);
    };
  }, []);
  const blocked = refused || (status?.enabled && !status.allowed);
  return (
    <>
      <h3>When NextRound is in the background</h3>
      <p>
        The timer keeps running if you lock the screen or switch apps, but cues cannot sound until
        you come back.
      </p>
      <div className="settings-group">
        <label>
          Notify me of round changes
          <input
            type="checkbox"
            checked={status?.enabled ?? false}
            disabled={!status || saving}
            onChange={async (event) => {
              const enabled = event.target.checked;
              setSaving(true);
              setError(null);
              try {
                const next = await invoke<Status>('set_background_alerts', { enabled });
                setStatus(next);
                setRefused(enabled && !next.allowed);
              } catch (error) {
                setError(String(error));
              } finally {
                setSaving(false);
              }
            }}
          />
        </label>
      </div>
      <p className="muted">
        Sends a notification when a round or rest starts and when the workout ends. Focus modes can
        silence them.
      </p>
      {blocked && (
        <div role="status">
          <p>Notifications are turned off for NextRound. Allow them in the Settings app.</p>
          <Button
            variant="secondary"
            onClick={() =>
              void invoke('open_alert_settings').catch((error) => setError(String(error)))
            }
          >
            Open notification settings
          </Button>
        </div>
      )}
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
    </>
  );
}
