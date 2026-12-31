//! Connects the sync rules in `sync.rs` to iCloud, the stored files and the app's screens.
use crate::{
    sync::{self, Incoming, State},
    templates::atomic_write,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

/// CloudKit refuses records over 1 MB, which only an extreme session result could reach.
const RECORD_LIMIT: usize = 900_000;
/// Versions that lost a conflict, kept for the person to look up. The oldest go first.
const REPLACED_LIMIT: usize = 200;
const DOCUMENTS: [(&str, &str); 4] = [
    ("templates", "workout-templates.json"),
    ("history", "workout-history.json"),
    ("personal", "personal-exercises.json"),
    ("training", "training-v1.json"),
];

/// Why sync turned itself off.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Paused {
    /// A different iCloud account signed in. Its data is only combined with this if asked.
    Account,
    /// The data was deleted from iCloud, here or on another device.
    Deleted,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Settings {
    enabled: bool,
    /// The person has been told that sync is on. Nothing is uploaded before that.
    informed: bool,
    paused: Option<Paused>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            informed: false,
            paused: None,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    available: bool,
    enabled: bool,
    informed: bool,
    paused: Option<Paused>,
    account: &'static str,
    busy: bool,
    error: Option<String>,
    synced_at: Option<u64>,
    /// Changes that are not in iCloud yet.
    pending: usize,
    /// Records from a newer version of the app.
    held: usize,
    replaced: usize,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Exchange {
    status: Status,
    /// Documents that changed on disk.
    changed: Vec<&'static str>,
    /// Settings to write to web storage. Exchange again afterwards.
    preferences: Map<String, Value>,
}
/// What to do after an event, once the lock is released.
#[derive(Debug, PartialEq)]
pub enum Then {
    Nothing,
    Tell,
    Stop,
}
#[derive(Debug, Deserialize)]
struct Record {
    name: String,
    #[serde(default)]
    version: u32,
    #[serde(default)]
    payload: String,
    tag: String,
}
impl Record {
    fn incoming(self) -> (String, Incoming) {
        let saved = Incoming::Saved {
            version: self.version,
            payload: self.payload,
            tag: self.tag,
        };
        (self.name, saved)
    }
}
#[derive(Debug, Deserialize)]
#[serde(tag = "event", rename_all = "camelCase")]
enum Event {
    /// CloudKit's position after everything reported before it.
    State {
        data: String,
    },
    /// `value` is a CKAccountStatus.
    Account {
        value: i64,
    },
    SignedIn {
        user: String,
    },
    SignedOut,
    Switched,
    Fetched {
        records: Vec<Record>,
        deleted: Vec<String>,
    },
    FetchDone,
    Saved {
        records: Vec<Record>,
    },
    /// iCloud holds a version this device has not seen.
    Conflict {
        record: Record,
    },
    /// A record to be replaced is gone.
    Vanished {
        name: String,
    },
    ZoneSaved,
    /// The place for the records is gone without the person having deleted it.
    ZoneLost,
    ZoneDeleted,
    /// `code` is a CKErrorCode.
    Failed {
        code: i64,
    },
    /// iCloud did not store this record, or the place for all records if `name` is empty.
    Rejected {
        name: String,
        code: i64,
    },
    Busy {
        value: bool,
    },
}

struct Inner {
    settings: Settings,
    state: State,
    outbox: BTreeMap<String, (String, Value)>,
    replaced: Vec<Value>,
    account: &'static str,
    busy: bool,
    error: Option<String>,
    /// Why these records are not in iCloud. A successful fetch does not clear it.
    rejected: BTreeMap<String, String>,
    /// Callbacks from an engine that was stopped carry an older number and are ignored.
    generation: u64,
    running: bool,
    /// The data as it was last compared, to skip work when nothing changed.
    seen: Option<String>,
}
pub struct Cloud {
    inner: Mutex<Inner>,
    data: PathBuf,
    settings: PathBuf,
    available: bool,
}
/// What the native engine needs to start.
#[derive(Debug, PartialEq)]
pub struct Start {
    pub generation: u64,
    pub engine: Option<String>,
    pub zone: bool,
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    match fs::read(path) {
        Ok(raw) => serde_json::from_slice(&raw)
            .map(Some)
            .map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}
fn write(path: &Path, value: &impl Serialize) -> Result<(), String> {
    atomic_write(path, &serde_json::to_vec(value).map_err(|e| e.to_string())?)
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}
fn account(status: i64) -> &'static str {
    match status {
        1 => "available",
        2 => "restricted",
        3 => "none",
        4 => "unavailable",
        _ => "unknown",
    }
}
fn message(code: i64) -> String {
    match code {
        3 | 4 => "iCloud cannot be reached. NextRound will try again.".into(),
        6 | 7 | 23 => "iCloud is busy. NextRound will try again.".into(),
        9 | 36 => "Check your iCloud account in the system settings.".into(),
        25 => "Your iCloud storage is full. Free some space, then choose Sync now.".into(),
        code => format!("iCloud could not save your data (error {code})."),
    }
}

impl Cloud {
    pub fn load(data: PathBuf, config: &Path, available: bool) -> Self {
        let settings = config.join("sync.json");
        // An unreadable setting must not turn on something the person may have turned off.
        let current = read(&settings).unwrap_or(Some(Settings {
            enabled: false,
            informed: true,
            paused: None,
        }));
        // Without its state, sync starts over and combines both sides again.
        let state = read::<State>(&data.join("sync-state.json"))
            .ok()
            .flatten()
            .filter(|state| state.version == 1)
            .unwrap_or_default();
        let replaced = read(&data.join("sync-replaced.json"))
            .ok()
            .flatten()
            .unwrap_or_default();
        Self {
            inner: Mutex::new(Inner {
                settings: current.unwrap_or_default(),
                state,
                outbox: BTreeMap::new(),
                replaced,
                account: "unknown",
                busy: false,
                error: None,
                rejected: BTreeMap::new(),
                generation: 0,
                running: false,
                seen: None,
            }),
            data,
            settings,
            available,
        }
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn save(&self, inner: &Inner) -> Result<(), String> {
        write(&self.data.join("sync-state.json"), &inner.state)
    }
    fn status_of(&self, inner: &Inner) -> Status {
        Status {
            available: self.available,
            enabled: inner.settings.enabled,
            informed: inner.settings.informed,
            paused: inner.settings.paused,
            account: inner.account,
            busy: inner.busy,
            error: inner
                .rejected
                .values()
                .next()
                .or(inner.error.as_ref())
                .cloned(),
            synced_at: inner.state.synced_at,
            pending: inner.outbox.len(),
            held: inner.state.held.len(),
            replaced: inner.replaced.len(),
        }
    }
    pub fn status(&self) -> Status {
        self.status_of(&self.lock())
    }
    pub fn replaced(&self) -> Value {
        json!(self.lock().replaced)
    }
    /// Returns what to start the engine with, or nothing if it should not run or already does.
    pub fn start(&self) -> Option<Start> {
        let mut inner = self.lock();
        let settings = inner.settings;
        if !self.available || !settings.enabled || !settings.informed || inner.running {
            return None;
        }
        inner.running = true;
        inner.generation += 1;
        inner.seen = None;
        inner.error = None;
        Some(Start {
            generation: inner.generation,
            engine: inner.state.engine.clone(),
            zone: inner.state.zone,
        })
    }
    fn stop(inner: &mut Inner) {
        inner.running = false;
        inner.generation += 1;
        inner.busy = false;
        inner.outbox.clear();
        inner.rejected.clear();
    }
    /// Stops without changing the setting. Like the methods below, returns the generation from
    /// which engines may run.
    pub fn halt(&self) -> u64 {
        let mut inner = self.lock();
        Self::stop(&mut inner);
        inner.generation
    }
    /// Also records that the person knows about sync.
    pub fn choose(&self, enabled: bool) -> Result<u64, String> {
        let mut inner = self.lock();
        let settings = Settings {
            enabled,
            informed: true,
            paused: None,
        };
        write(&self.settings, &settings)?;
        inner.settings = settings;
        if !enabled {
            Self::stop(&mut inner);
            inner.error = None;
        }
        Ok(inner.generation)
    }
    /// Turns sync off and forgets what this device and iCloud had in common.
    pub fn pause(&self, reason: Paused) -> Result<u64, String> {
        let mut inner = self.lock();
        self.pause_locked(&mut inner, reason)?;
        Ok(inner.generation)
    }
    fn pause_locked(&self, inner: &mut Inner, reason: Paused) -> Result<(), String> {
        Self::stop(inner);
        inner.state.reset();
        inner.settings.enabled = false;
        inner.settings.paused = Some(reason);
        // Off first: a stopped sync with old state is safe, a running one without state is not.
        write(&self.settings, &inner.settings)?;
        self.save(inner)
    }
    /// Handles one report from CloudKit.
    pub fn handle(&self, generation: u64, raw: &str) -> Result<Then, String> {
        let event: Event = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        let mut inner = self.lock();
        let inner = &mut *inner;
        if generation != inner.generation || !inner.running {
            return Ok(Then::Nothing);
        }
        match event {
            Event::State { data } => {
                inner.state.engine = Some(data);
                // Reported records are only sent again if this position was not stored, so both
                // are written together.
                self.save(inner)?;
                return Ok(Then::Nothing);
            }
            Event::Account { value } => inner.account = account(value),
            Event::SignedIn { user } => {
                inner.account = "available";
                if inner.state.account.as_ref().is_some_and(|a| *a != user) {
                    self.pause_locked(inner, Paused::Account)?;
                    return Ok(Then::Stop);
                }
                inner.state.account = Some(user);
                inner.seen = None;
            }
            Event::SignedOut => inner.account = "none",
            Event::Switched => {
                self.pause_locked(inner, Paused::Account)?;
                return Ok(Then::Stop);
            }
            Event::Fetched { records, deleted } => {
                for (name, incoming) in records.into_iter().map(Record::incoming) {
                    inner.state.receive(name, incoming);
                }
                for name in deleted {
                    inner.state.receive(name, Incoming::Deleted);
                }
                inner.seen = None;
            }
            Event::FetchDone => {
                inner.state.synced_at = Some(now());
                inner.error = None;
            }
            Event::Saved { records } => {
                for record in records {
                    inner.outbox.remove(&record.name);
                    inner.rejected.remove(&record.name);
                    inner.state.sent(&record.payload, record.tag);
                }
                inner.state.synced_at = Some(now());
                inner.error = None;
                inner.seen = None;
            }
            Event::Conflict { record } => {
                let (name, incoming) = record.incoming();
                inner.rejected.remove(&name);
                inner.state.receive(name, incoming);
                inner.seen = None;
            }
            Event::Vanished { name } => {
                inner.state.vanished(&name);
                inner.seen = None;
            }
            Event::ZoneSaved => {
                inner.state.zone = true;
                inner.rejected.remove("");
            }
            Event::ZoneLost => {
                let known = std::mem::take(&mut inner.state);
                inner.state.account = known.account;
                inner.state.engine = known.engine;
                inner.state.inbox = known.inbox;
                inner.seen = None;
            }
            Event::ZoneDeleted => {
                self.pause_locked(inner, Paused::Deleted)?;
                return Ok(Then::Stop);
            }
            Event::Failed { code } => inner.error = Some(message(code)),
            Event::Rejected { name, code } => {
                inner.rejected.insert(name, message(code));
            }
            Event::Busy { value } => inner.busy = value,
        }
        Ok(Then::Tell)
    }
    /// Cheap to compute, and different whenever a file or setting was written.
    fn fingerprint(&self, preferences: &Value, apply: bool) -> String {
        let files = DOCUMENTS.map(|(_, file)| {
            fs::metadata(self.data.join(file))
                .ok()
                .map(|m| (m.len(), m.modified().ok()))
        });
        format!("{files:?}{preferences}{apply}")
    }
    pub fn unchanged(&self, preferences: &Value, apply: bool) -> Option<Status> {
        let inner = self.lock();
        let same = inner.seen.as_ref() == Some(&self.fingerprint(preferences, apply));
        let idle = !inner.running || (same && (inner.state.inbox.is_empty() || !apply));
        idle.then(|| self.status_of(&inner))
    }
    /// Combines what was received with `dataset`, stores the result and works out what to send.
    /// The caller holds the locks of all stores. Without `apply`, local changes are only sent.
    pub fn exchange(
        &self,
        mut dataset: Value,
        apply: bool,
    ) -> Result<(Exchange, Option<String>), String> {
        let mut inner = self.lock();
        let inner = &mut *inner;
        let mut changed = Vec::new();
        let mut preferences = Map::new();
        let missing: Vec<_> = DOCUMENTS
            .iter()
            .filter(|(_, file)| !self.data.join(file).exists())
            .map(|(document, _)| *document)
            .collect();
        inner.state.keep_missing(&dataset, &missing);
        if apply {
            if inner.state.base.is_empty() && !inner.state.inbox.is_empty() {
                // The first time both sides are combined, keep what was here before.
                write(&self.data.join("before-sync.json"), &dataset)?;
            }
            let plan = inner.state.plan(&dataset);
            // Files first. If the app stops before the state is saved, the same plan is made again.
            for (document, file) in DOCUMENTS {
                if plan.dataset[document] != dataset[document] {
                    check(document, &plan.dataset[document])?;
                    write(&self.data.join(file), &plan.dataset[document])?;
                    changed.push(document);
                }
            }
            if !plan.replaced.is_empty() {
                let at = now();
                inner.replaced.extend(
                    plan.replaced
                        .iter()
                        .map(|(key, value)| json!({"at":at,"key":key,"value":value})),
                );
                let excess = inner.replaced.len().saturating_sub(REPLACED_LIMIT);
                inner.replaced.drain(..excess);
                write(&self.data.join("sync-replaced.json"), &inner.replaced)?;
            }
            preferences = plan.preferences.clone();
            let stored = dataset["preferences"].take();
            dataset = plan.dataset.clone();
            dataset["preferences"] = stored;
            inner.state.finish(plan);
            self.save(inner)?;
        }
        inner.outbox = inner.state.outbox(&dataset);
        inner.seen = Some(self.fingerprint(&dataset["preferences"], apply));
        let Inner {
            outbox, rejected, ..
        } = inner;
        rejected.retain(|name, _| name.is_empty() || outbox.contains_key(name));
        let mut queue = Map::new();
        for (name, (key, value)) in &inner.outbox {
            let payload = sync::payload(key, value);
            if payload.len() > RECORD_LIMIT {
                inner.rejected.insert(
                    name.clone(),
                    "One item is too large for iCloud and stays here.".into(),
                );
                continue;
            }
            queue.insert(
                name.clone(),
                json!({"version":sync::FORMAT,"payload":payload,"tag":inner.state.tag(key)}),
            );
        }
        let exchange = Exchange {
            status: self.status_of(inner),
            changed,
            preferences,
        };
        let queue = inner.running.then(|| Value::Object(queue).to_string());
        Ok((exchange, queue))
    }
}
fn check(document: &str, value: &Value) -> Result<(), String> {
    match document {
        "templates" => crate::templates::normalize(value.clone()).map(|_| ()),
        "history" => crate::history::normalize(value.clone()).map(|_| ()),
        "personal" => crate::exercises::validate_document(value),
        _ => {
            if value.to_string().len() > crate::training::FILE_LIMIT {
                return Err("Your combined training history is too large for this version.".into());
            }
            crate::training::validate(value)
        }
    }
}

pub use device::*;
mod device {
    use super::{Cloud, Exchange, Paused, Status, Then};
    use serde_json::{Map, Value};
    use std::{
        ffi::{c_char, c_int, c_void, CStr, CString},
        ptr,
        sync::mpsc,
    };
    use tauri::{AppHandle, Emitter, Manager, State};

    extern "C" {
        fn nr_sync_available() -> c_int;
        fn nr_sync_start(
            generation: u64,
            engine: *const c_char,
            zone: c_int,
            event: extern "C" fn(*mut c_void, u64, *const c_char),
            context: *mut c_void,
        );
        fn nr_sync_stop(generation: u64);
        fn nr_sync_queue(records: *const c_char);
        fn nr_sync_now();
        fn nr_sync_delete(done: extern "C" fn(*mut c_void, c_int), context: *mut c_void);
    }

    extern "C" fn reported(context: *mut c_void, generation: u64, event: *const c_char) {
        let app = unsafe { &*context.cast::<AppHandle>() };
        let event = unsafe { CStr::from_ptr(event) }.to_string_lossy();
        match app.state::<Cloud>().handle(generation, &event) {
            Ok(Then::Nothing) => return,
            Ok(Then::Tell) => {}
            Ok(Then::Stop) => unsafe { nr_sync_stop(generation + 1) },
            Err(error) => eprintln!("iCloud sync: {error}"),
        }
        let _ = app.emit("sync-changed", ());
    }
    pub fn manage(app: &AppHandle) -> Result<(), String> {
        let path = app.path();
        app.manage(Cloud::load(
            path.app_data_dir().map_err(|e| e.to_string())?,
            &path.app_config_dir().map_err(|e| e.to_string())?,
            unsafe { nr_sync_available() } != 0,
        ));
        start(app);
        Ok(())
    }
    fn start(app: &AppHandle) {
        let Some(start) = app.state::<Cloud>().start() else {
            return;
        };
        let engine = start.engine.and_then(|engine| CString::new(engine).ok());
        // The engine reports for the rest of the process, so its copy of the handle is never freed.
        let context = Box::into_raw(Box::new(app.clone())).cast();
        unsafe {
            nr_sync_start(
                start.generation,
                engine.as_ref().map_or(ptr::null(), |e| e.as_ptr()),
                start.zone.into(),
                reported,
                context,
            )
        }
    }

    #[tauri::command]
    pub fn sync_status(cloud: State<'_, Cloud>) -> Status {
        cloud.status()
    }
    /// Reads and writes files, so it does not run on the main thread.
    #[tauri::command(async)]
    pub fn sync_exchange(
        app: AppHandle,
        preferences: Value,
        apply: bool,
    ) -> Result<Exchange, String> {
        let cloud = app.state::<Cloud>();
        let idle = |status| Exchange {
            status,
            changed: Vec::new(),
            preferences: Map::new(),
        };
        if let Some(status) = cloud.unchanged(&preferences, apply) {
            return Ok(idle(status));
        }
        // Refused during a workout, while a note is edited or an update installs. It waits.
        let result = crate::backup::synchronize(&app, preferences, |dataset| {
            cloud.exchange(dataset, apply)
        })?;
        let Some((exchange, queue)) = result else {
            return Ok(idle(cloud.status()));
        };
        if let Some(queue) = queue.and_then(|queue| CString::new(queue).ok()) {
            unsafe { nr_sync_queue(queue.as_ptr()) }
        }
        Ok(exchange)
    }
    #[tauri::command]
    pub fn set_sync_enabled(app: AppHandle, enabled: bool) -> Result<Status, String> {
        let cloud = app.state::<Cloud>();
        let generation = cloud.choose(enabled)?;
        if enabled {
            start(&app);
        } else {
            unsafe { nr_sync_stop(generation) }
        }
        Ok(cloud.status())
    }
    #[tauri::command]
    pub fn sync_now(cloud: State<'_, Cloud>) {
        if cloud.lock().running {
            unsafe { nr_sync_now() }
        }
    }
    extern "C" fn deleted(context: *mut c_void, code: c_int) {
        // The native side answers exactly once, so ownership returns here exactly once.
        let sender = unsafe { Box::from_raw(context.cast::<mpsc::Sender<c_int>>()) };
        let _ = sender.send(code);
    }
    /// Removes everything from iCloud and turns sync off. The data on this device stays.
    #[tauri::command]
    pub async fn delete_synced_data(app: AppHandle) -> Result<Status, String> {
        if !app.state::<Cloud>().available {
            return Err("iCloud is not available in this version of NextRound.".into());
        }
        // A change on its way could otherwise bring the data back. If the app stops before the end,
        // the next start notices whether the data is gone.
        unsafe { nr_sync_stop(app.state::<Cloud>().halt()) }
        let (sender, receiver) = mpsc::channel::<c_int>();
        unsafe { nr_sync_delete(deleted, Box::into_raw(Box::new(sender)).cast()) }
        let code = tauri::async_runtime::spawn_blocking(move || receiver.recv())
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        if code != 0 {
            start(&app);
            return Err(format!(
                "Your data could not be deleted from iCloud (error {code}). Nothing was changed."
            ));
        }
        let cloud = app.state::<Cloud>();
        let generation = cloud.pause(Paused::Deleted)?;
        unsafe { nr_sync_stop(generation) }
        Ok(cloud.status())
    }
    /// Versions that were replaced by a change from another device.
    #[tauri::command]
    pub fn replaced_versions(cloud: State<'_, Cloud>) -> Value {
        cloud.replaced()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cloud(name: &str) -> Cloud {
        let dir = std::env::temp_dir().join(format!("nextround-cloud-{name}-{}", now()));
        fs::create_dir_all(&dir).unwrap();
        Cloud::load(dir.clone(), &dir, true)
    }
    fn reload(cloud: &Cloud) -> Cloud {
        Cloud::load(cloud.data.clone(), &cloud.data, true)
    }
    fn dataset(cloud: &Cloud, favourites: Option<&str>) -> Value {
        let file =
            |name: &str, empty: Value| read(&cloud.data.join(name)).unwrap().unwrap_or(empty);
        let mut preferences = json!({});
        if let Some(favourites) = favourites {
            preferences["nextround.exercise-favorites.v1"] = json!(favourites);
        }
        json!({
            "templates": file("workout-templates.json", json!({"version":2,"templates":[],"collections":[]})),
            "history": file("workout-history.json", json!({"version":1,"results":[]})),
            "personal": file("personal-exercises.json", json!({"version":1,"exercises":[]})),
            "training": file("training-v1.json", json!({"version":1,"sessions":[],"results":[],"actuals":{},"recovery":null})),
            "preferences": preferences,
        })
    }
    fn collection(name: &str, tag: &str) -> Value {
        let value = json!({"id":"c1","name":name,"workoutIds":[]});
        json!({"name":"collection:c1","version":1,"tag":tag,"payload":sync::payload("collection:c1", &value)})
    }
    fn send(cloud: &Cloud, event: Value) -> Then {
        let generation = cloud.lock().generation;
        cloud.handle(generation, &event.to_string()).unwrap()
    }

    #[test]
    fn is_on_by_default_but_waits_until_the_person_was_told() {
        let c = cloud("default");
        assert!(c.status().enabled && !c.status().informed);
        assert_eq!(c.start(), None);
        c.choose(true).unwrap();
        assert!(c.start().is_some());
        assert_eq!(c.start(), None);
        c.choose(false).unwrap();
        let c = reload(&c);
        assert!(!c.status().enabled && c.status().informed);
        assert_eq!(c.start(), None);
        // A damaged setting is not read as consent.
        fs::write(&c.settings, "{").unwrap();
        assert!(!reload(&c).status().enabled);
        assert_eq!(
            Cloud::load(c.data.clone(), Path::new("/nowhere"), false).start(),
            None
        );
    }
    #[test]
    fn received_records_are_stored_and_survive_a_restart() {
        let c = cloud("receive");
        c.choose(true).unwrap();
        c.start().unwrap();
        send(&c, json!({"event":"signedIn","user":"me"}));
        send(
            &c,
            json!({"event":"fetched","records":[collection("Mornings","t1")],"deleted":[]}),
        );
        assert_eq!(
            send(&c, json!({"event":"state","data":"position"})),
            Then::Nothing
        );
        // Closed before the app could apply it.
        let c = reload(&c);
        let start = c.start().unwrap();
        assert_eq!(start.engine.as_deref(), Some("position"));
        assert!(c.unchanged(&json!({}), true).is_none());
        let (exchange, queue) = c.exchange(dataset(&c, None), true).unwrap();
        assert_eq!(exchange.changed, ["templates"]);
        assert_eq!(queue.as_deref(), Some("{}"));
        assert_eq!(
            dataset(&c, None)["templates"]["collections"][0]["name"],
            "Mornings"
        );
        let before: Value = read(&c.data.join("before-sync.json")).unwrap().unwrap();
        assert_eq!(before["templates"]["collections"], json!([]));
        assert!(c.unchanged(&json!({}), true).is_some());
    }
    #[test]
    fn local_changes_are_queued_until_icloud_confirms_them() {
        let c = cloud("send");
        c.choose(true).unwrap();
        c.start().unwrap();
        let favourites = r#"{"version":1,"ids":["squat"]}"#;
        let (exchange, queue) = c.exchange(dataset(&c, Some(favourites)), true).unwrap();
        assert_eq!(exchange.status.pending, 1);
        let queue: Value = serde_json::from_str(&queue.unwrap()).unwrap();
        assert_eq!(queue["favourites"]["tag"], Value::Null);
        let payload = &queue["favourites"]["payload"];
        send(
            &c,
            json!({"event":"saved","records":[{"name":"favourites","payload":payload,"tag":"t1"}]}),
        );
        let (exchange, queue) = c.exchange(dataset(&c, Some(favourites)), true).unwrap();
        assert_eq!(exchange.status.pending, 0);
        assert_eq!(queue.as_deref(), Some("{}"));
        // Settings from another device are handed over until web storage has them.
        let incoming = json!({"version":1,"ids":["plank","squat"]});
        send(
            &c,
            json!({"event":"fetched","deleted":[],"records":[{"name":"favourites","version":1,
                "tag":"t2","payload":sync::payload("favourites", &incoming)}]}),
        );
        for _ in 0..2 {
            let (exchange, queue) = c.exchange(dataset(&c, Some(favourites)), true).unwrap();
            assert_eq!(exchange.preferences.len(), 1);
            assert_eq!(queue.as_deref(), Some("{}"));
        }
        let (exchange, _) = c
            .exchange(dataset(&c, Some(&incoming.to_string())), true)
            .unwrap();
        assert!(exchange.preferences.is_empty());
        assert_eq!(exchange.status.pending, 0);
    }
    #[test]
    fn another_account_or_deleted_data_turns_sync_off_and_keeps_local_data() {
        for (event, paused) in [
            (json!({"event":"signedIn","user":"other"}), Paused::Account),
            (json!({"event":"switched"}), Paused::Account),
            (json!({"event":"zoneDeleted"}), Paused::Deleted),
        ] {
            let c = cloud("account");
            c.choose(true).unwrap();
            let first = c.start().unwrap();
            send(&c, json!({"event":"signedIn","user":"me"}));
            send(&c, json!({"event":"signedOut"}));
            assert_eq!(c.status().account, "none");
            assert!(c.status().enabled);
            send(&c, json!({"event":"signedIn","user":"me"}));
            send(
                &c,
                json!({"event":"fetched","records":[collection("Mornings","t1")],"deleted":[]}),
            );
            c.exchange(dataset(&c, None), true).unwrap();
            assert_eq!(send(&c, event), Then::Stop);
            let c = reload(&c);
            assert_eq!(c.status().paused, Some(paused));
            assert_eq!(c.start(), None);
            assert_eq!(
                dataset(&c, None)["templates"]["collections"][0]["name"],
                "Mornings"
            );
            // Late answers from the stopped engine change nothing.
            let late = json!({"event":"signedIn","user":"me"}).to_string();
            assert_eq!(c.handle(first.generation, &late).unwrap(), Then::Nothing);
            // Turning it on again starts from scratch and uploads what is here.
            c.choose(true).unwrap();
            assert_eq!(c.start().unwrap().engine, None);
            let (exchange, _) = c.exchange(dataset(&c, None), true).unwrap();
            assert_eq!(exchange.status.pending, 1);
        }
    }
    #[test]
    fn a_lost_file_does_not_delete_anything_in_icloud() {
        let c = cloud("lost");
        c.choose(true).unwrap();
        c.start().unwrap();
        send(
            &c,
            json!({"event":"fetched","records":[collection("Mornings","t1")],"deleted":[]}),
        );
        c.exchange(dataset(&c, None), true).unwrap();
        fs::remove_file(c.data.join("workout-templates.json")).unwrap();
        let (exchange, queue) = c.exchange(dataset(&c, None), true).unwrap();
        assert_eq!(exchange.changed, ["templates"]);
        assert_eq!(queue.as_deref(), Some("{}"));
        // An empty file is different: the person deleted everything or restored an empty backup.
        let empty = json!({"version":2,"templates":[],"collections":[]});
        write(&c.data.join("workout-templates.json"), &empty).unwrap();
        let (exchange, queue) = c.exchange(dataset(&c, None), true).unwrap();
        assert_eq!(exchange.status.pending, 1);
        assert!(queue.unwrap().contains(r#"\"value\":null"#));
    }
    #[test]
    fn a_lost_zone_is_filled_again_and_errors_are_explained() {
        let c = cloud("zone");
        c.choose(true).unwrap();
        c.start().unwrap();
        send(&c, json!({"event":"zoneSaved"}));
        send(
            &c,
            json!({"event":"fetched","records":[collection("Mornings","t1")],"deleted":[]}),
        );
        c.exchange(dataset(&c, None), true).unwrap();
        send(&c, json!({"event":"zoneLost"}));
        let (exchange, queue) = c.exchange(dataset(&c, None), true).unwrap();
        assert_eq!(exchange.status.pending, 1);
        assert!(queue.unwrap().contains("Mornings"));
        send(&c, json!({"event":"failed","code":25}));
        assert!(c.status().error.unwrap().contains("storage is full"));
        send(&c, json!({"event":"fetchDone"}));
        assert_eq!(c.status().error, None);
    }
    #[test]
    fn a_refused_record_keeps_its_reason_until_it_is_saved() {
        let c = cloud("rejected");
        c.choose(true).unwrap();
        c.start().unwrap();
        send(&c, json!({"event":"signedIn","user":"me"}));
        let templates = json!({"version":2,"templates":[],"collections":[{"id":"c1","name":"Mornings","workoutIds":[]}]});
        write(&c.data.join("workout-templates.json"), &templates).unwrap();
        c.exchange(dataset(&c, None), true).unwrap();
        let name = "collection:c1";
        assert!(c.lock().outbox.contains_key(name));
        send(&c, json!({"event":"rejected","name":name,"code":25}));
        send(&c, json!({"event":"fetchDone"}));
        assert!(c.status().error.unwrap().contains("storage is full"));
        c.exchange(dataset(&c, None), true).unwrap();
        assert!(c.status().error.is_some());
        send(
            &c,
            json!({"event":"saved","records":[collection("Mornings", "1")]}),
        );
        assert_eq!(c.status().error, None);
        assert_eq!(c.status().pending, 0);
    }
    #[test]
    fn deleting_stops_the_engine_first_and_can_start_again() {
        let c = cloud("halt");
        c.choose(true).unwrap();
        let first = c.start().unwrap().generation;
        let floor = c.halt();
        assert!(first < floor);
        assert_eq!(
            c.handle(first, r#"{"event":"zoneSaved"}"#),
            Ok(Then::Nothing)
        );
        assert!(c.status().enabled);
        assert!(c.start().unwrap().generation >= floor);
    }
}
