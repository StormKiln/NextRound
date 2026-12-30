import { BackgroundAlerts } from './background-alerts';

export function IosSettings() {
  return (
    <>
      <h3>General</h3>
      <p>The screen stays on while a workout is running.</p>
      <p className="muted">
        Timing cues play alongside your music, and also when the device is set to silent. Use the
        volume buttons to adjust them.
      </p>
      <BackgroundAlerts />
    </>
  );
}
