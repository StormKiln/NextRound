//! Optional notifications for the cues that fall while iOS has the app suspended.
use crate::timer::{self, Config, Mode};
use serde::Serialize;

/// iOS keeps at most 64 pending notifications per app and silently drops the rest.
const LIMIT: usize = 60;
/// Open-ended workouts have no last cue to look for.
const HORIZON_SECONDS: u64 = 24 * 60 * 60;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    /// The only block, or the last one of a session.
    Final,
    /// A session block with more to follow.
    Block,
    /// The rest between two session blocks.
    Rest,
}
#[derive(Debug, PartialEq, Serialize)]
pub struct Alert {
    /// Milliseconds from now.
    pub after: u64,
    pub title: String,
    pub body: String,
}

/// The round, rest and finish cues still ahead of a workout running at `elapsed` milliseconds.
pub fn plan(config: &Config, elapsed: u64, stage: Stage) -> Vec<Alert> {
    let mut alerts: Vec<Alert> = Vec::new();
    let first = elapsed / 1000 + 1;
    for second in first..=first + HORIZON_SECONDS {
        let Some(cue) = timer::cue_at(config, second * 1000) else {
            continue;
        };
        if !matches!(cue, "beep" | "rest" | "complete") {
            continue;
        }
        let (title, body) = describe(config, second * 1000, cue, stage);
        let alert = Alert {
            after: second * 1000 - elapsed,
            title,
            body,
        };
        // The finish matters most, so it takes the last place when there are too many cues.
        if alerts.len() < LIMIT - 1 || cue == "complete" {
            alerts.push(alert);
        }
        if cue == "complete" {
            break;
        }
    }
    alerts
}

fn describe(config: &Config, at: u64, cue: &str, stage: Stage) -> (String, String) {
    let state = timer::snapshot(config, at);
    if cue == "complete" {
        let (title, body) = match stage {
            Stage::Rest => ("Rest complete", "Open NextRound to start the next block."),
            Stage::Block => ("Block complete", "Open NextRound to continue your session."),
            Stage::Final if state.outcome.is_some() => {
                ("Time cap reached", "Open NextRound to save your result.")
            }
            Stage::Final => ("Workout complete", "Open NextRound to save your result."),
        };
        return (title.into(), body.into());
    }
    let rounds = match config.mode {
        Mode::Emom => config.minutes,
        Mode::Intervals => config.rounds.unwrap_or(0),
        _ => return ("Go!".into(), "Your workout has started.".into()),
    };
    if cue == "rest" {
        return (
            "Rest".into(),
            format!(
                "Round {} of {rounds} starts in {} seconds.",
                state.round_index + 2,
                config.rest_seconds.unwrap_or(0)
            ),
        );
    }
    (
        format!("Round {} of {rounds}", state.round_index + 1),
        config
            .exercises
            .get(state.exercise_index)
            .map_or_else(|| "Go!".into(), |exercise| exercise.name.clone()),
    )
}

#[cfg(target_os = "ios")]
pub use device::*;
#[cfg(target_os = "ios")]
mod device {
    use super::{Alert, Stage};
    use crate::Shared;
    use std::{
        ffi::{c_char, c_int, c_void, CString},
        path::PathBuf,
        sync::{mpsc, Mutex},
    };
    use tauri::{Manager, State};

    extern "C" {
        fn nr_watch_visibility(changed: extern "C" fn(*mut c_void, c_int), context: *mut c_void);
        fn nr_alerts_schedule(json: *const c_char);
        fn nr_alerts_clear();
        fn nr_alerts_permission(
            ask: c_int,
            done: extern "C" fn(*mut c_void, c_int),
            context: *mut c_void,
        );
        fn nr_alerts_open_settings();
    }

    pub struct Preference {
        enabled: Mutex<bool>,
        path: PathBuf,
    }
    impl Preference {
        pub fn load(path: PathBuf) -> Self {
            let enabled = std::fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or(false);
            Self {
                enabled: Mutex::new(enabled),
                path,
            }
        }
        fn enabled(&self) -> bool {
            *self.enabled.lock().unwrap_or_else(|e| e.into_inner())
        }
        fn save(&self, enabled: bool) -> Result<(), String> {
            let mut current = self.enabled.lock().map_err(|_| "Setting unavailable")?;
            if let Some(parent) = self.path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let temporary = self.path.with_extension("json.tmp");
            std::fs::write(&temporary, enabled.to_string())
                .and_then(|()| std::fs::rename(&temporary, &self.path))
                .map_err(|e| e.to_string())?;
            *current = enabled;
            Ok(())
        }
    }

    /// Follows the app in and out of the background for the rest of the process.
    pub fn watch(app: tauri::AppHandle) {
        unsafe { nr_watch_visibility(visibility_changed, Box::into_raw(Box::new(app)).cast()) }
    }
    extern "C" fn visibility_changed(context: *mut c_void, visible: c_int) {
        let app = unsafe { &*context.cast::<tauri::AppHandle>() };
        let runtime = app.state::<Shared>();
        let mut rt = runtime.lock().unwrap_or_else(|e| e.into_inner());
        rt.update();
        rt.background = visible == 0;
        if visible != 0 {
            // iOS does not always suspend the app, but cues were silent either way, so say so.
            if let Some(session) = rt.session.as_mut() {
                session.catch_up(0);
            }
            unsafe { nr_alerts_clear() }
            return;
        }
        rt.audio.stop();
        if !app.state::<Preference>().enabled() {
            return;
        }
        let stage = match (rt.training_active, rt.training_final, rt.training_silent) {
            (true, _, true) => Stage::Rest,
            (true, false, false) => Stage::Block,
            _ => Stage::Final,
        };
        if let Some(session) = rt.session.as_ref().filter(|s| s.active() && !s.paused) {
            schedule(&super::plan(&session.config, session.elapsed, stage));
        }
    }
    fn schedule(alerts: &[Alert]) {
        // JSON escapes NUL, so the conversion only fails if serialization does.
        if let Some(json) = serde_json::to_string(alerts)
            .ok()
            .and_then(|json| CString::new(json).ok())
        {
            unsafe { nr_alerts_schedule(json.as_ptr()) }
        }
    }

    extern "C" fn answered(context: *mut c_void, allowed: c_int) {
        // The native side answers exactly once, so ownership returns here exactly once.
        let sender = unsafe { Box::from_raw(context.cast::<mpsc::Sender<bool>>()) };
        let _ = sender.send(allowed != 0);
    }
    async fn permission(ask: bool) -> Result<bool, String> {
        let (sender, receiver) = mpsc::channel::<bool>();
        unsafe {
            nr_alerts_permission(ask.into(), answered, Box::into_raw(Box::new(sender)).cast())
        }
        tauri::async_runtime::spawn_blocking(move || receiver.recv())
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }

    #[tauri::command]
    pub fn background_alerts(preference: State<'_, Preference>) -> bool {
        preference.enabled()
    }
    /// Separate from the setting because iOS can take a while to answer.
    #[tauri::command]
    pub async fn background_alerts_allowed() -> Result<bool, String> {
        permission(false).await
    }
    /// Returns whether alerts are now on. Asks for permission the first time; iOS remembers the answer.
    #[tauri::command]
    pub async fn set_background_alerts(
        enabled: bool,
        preference: State<'_, Preference>,
    ) -> Result<bool, String> {
        let enabled = enabled && permission(true).await?;
        preference.save(enabled)?;
        Ok(enabled)
    }
    #[tauri::command]
    pub fn open_alert_settings() {
        unsafe { nr_alerts_open_settings() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(json: serde_json::Value) -> Config {
        let config: Config = serde_json::from_value(json).unwrap();
        timer::validate(&config).unwrap();
        config
    }
    fn intervals(rounds: u32) -> Config {
        config(serde_json::json!({
            "type": "intervals", "workSeconds": 20, "restSeconds": 10, "rounds": rounds,
            "leadInSeconds": 10, "warningSeconds": 3,
            "exercises": [{ "id": "a", "name": "Squat" }, { "id": "b", "name": "Row" }],
        }))
    }
    fn titles(alerts: &[Alert]) -> Vec<&str> {
        alerts.iter().map(|a| a.title.as_str()).collect()
    }

    #[test]
    fn announces_rounds_rests_and_the_finish_from_the_current_position() {
        let alerts = plan(&intervals(2), 0, Stage::Final);
        assert_eq!(
            alerts.iter().map(|a| a.after).collect::<Vec<_>>(),
            [10_000, 30_000, 40_000, 60_000]
        );
        assert_eq!(
            titles(&alerts),
            ["Round 1 of 2", "Rest", "Round 2 of 2", "Workout complete"]
        );
        assert_eq!(alerts[1].body, "Round 2 of 2 starts in 10 seconds.");
        assert_eq!(alerts[2].body, "Row");

        // A cue that has already sounded is not announced again.
        let later = plan(&intervals(2), 30_250, Stage::Block);
        assert_eq!(titles(&later), ["Round 2 of 2", "Block complete"]);
        assert_eq!(later[0].after, 9_750);
    }

    #[test]
    fn stays_under_the_system_limit_and_always_keeps_the_finish() {
        let alerts = plan(&intervals(50), 0, Stage::Final);
        assert_eq!(alerts.len(), LIMIT);
        assert_eq!(alerts[LIMIT - 1].title, "Workout complete");
        assert_eq!(alerts[LIMIT - 1].after, (10 + 50 * 30 - 10) * 1000);
    }

    #[test]
    fn describes_caps_rests_and_open_ended_workouts() {
        let countdown = config(serde_json::json!({
            "type": "countdown", "durationSeconds": 60, "leadInSeconds": 0, "warningSeconds": 0,
        }));
        assert_eq!(titles(&plan(&countdown, 0, Stage::Rest)), ["Rest complete"]);
        let for_time = |cap: Option<u32>| {
            let mut value = serde_json::json!({
                "type": "forTime", "leadInSeconds": 5, "warningSeconds": 3,
                "exercises": [{ "id": "a", "name": "Row", "target": { "unit": "reps", "value": 5 } }],
            });
            if let Some(cap) = cap {
                value["timeCapSeconds"] = cap.into();
            }
            config(value)
        };
        assert_eq!(
            titles(&plan(&for_time(Some(60)), 0, Stage::Final)),
            ["Go!", "Time cap reached"]
        );
        assert!(plan(&for_time(None), 5_000, Stage::Final).is_empty());
    }
}
