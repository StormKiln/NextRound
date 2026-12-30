import { invoke } from '@tauri-apps/api/core';
import { useEffect, useState } from 'react';
import { Button } from '@/components/ui/button';
import { native } from '@/native/adapter';

export function BackgroundAlerts() {
  const [enabled, setEnabled] = useState<boolean | null>(null);
  const [allowed, setAllowed] = useState<boolean | null>(null);
  const [saving, setSaving] = useState(false);
  const [refused, setRefused] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!native) return;
    let disposed = false;
    const read = () => {
      if (document.visibilityState === 'hidden') return;
      const failed = (error: unknown) => !disposed && setError(String(error));
      void invoke<boolean>('background_alerts')
        .then((value) => !disposed && setEnabled(value))
        .catch(failed);
      void invoke<boolean>('background_alerts_allowed')
        .then((value) => {
          if (disposed) return;
          setAllowed(value);
          if (value) setRefused(false);
        })
        .catch(failed);
    };
    read();
    // Permission may have changed in the Settings app.
    document.addEventListener('visibilitychange', read);
    return () => {
      disposed = true;
      document.removeEventListener('visibilitychange', read);
    };
  }, []);
  const blocked = refused || (enabled && allowed === false);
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
            checked={enabled ?? false}
            disabled={enabled === null || saving}
            onChange={async (event) => {
              const wanted = event.target.checked;
              setSaving(true);
              setError(null);
              try {
                const next = await invoke<boolean>('set_background_alerts', { enabled: wanted });
                setEnabled(next);
                if (next) setAllowed(true);
                setRefused(wanted && !next);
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
