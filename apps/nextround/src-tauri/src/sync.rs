//! Decides what has to be sent to iCloud and how changes from other devices are combined with local
//! ones. It knows nothing about CloudKit, the UI or files, so every rule here can be tested directly.
//!
//! The last version both sides agreed on (`base`) is kept for every record. Comparing it with the
//! current data yields local edits and deletions, so the stores need no change log of their own and
//! a crash cannot lose one.
use crate::{exercises, history, templates, training};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// Raise this when an older app could misread a record. It then keeps the record untouched.
pub const FORMAT: u32 = 1;
const NOTE_LIMIT: usize = 2000;
const FAVOURITES: &str = "nextround.exercise-favorites.v1";
const EQUIPMENT: &str = "nextround.equipment.v1";

/// Every synced item, by a key such as `workout:ID`.
pub type Records = BTreeMap<String, Value>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// `null` once deleted. The marker stays in iCloud, so a deletion goes through the same version
    /// check as an edit and cannot remove a change that this device has not seen.
    pub value: Value,
    /// CloudKit's opaque version of the record, needed to replace it.
    pub tag: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "camelCase")]
pub enum Incoming {
    Saved {
        version: u32,
        payload: String,
        tag: String,
    },
    Deleted,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub version: u32,
    /// The iCloud account that `base` and `engine` belong to.
    #[serde(default)]
    pub account: Option<String>,
    /// CloudKit's own position, passed back to it unchanged.
    #[serde(default)]
    pub engine: Option<String>,
    #[serde(default)]
    pub zone: bool,
    /// When the last fetch finished, in milliseconds since 1970.
    #[serde(default)]
    pub synced_at: Option<u64>,
    #[serde(default)]
    pub base: BTreeMap<String, Entry>,
    /// Received but not yet applied, by record name. Kept on disk because CloudKit sends it once.
    #[serde(default)]
    pub inbox: BTreeMap<String, Incoming>,
    /// Records this version cannot read.
    #[serde(default)]
    pub held: BTreeMap<String, Incoming>,
    /// Collection members that are not on this device (yet), by collection key.
    #[serde(default)]
    pub missing: BTreeMap<String, BTreeSet<String>>,
}
/// What applying the inbox would do.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub dataset: Value,
    /// Settings that live in web storage and have to be written there. Their records stay queued
    /// until the next plan finds them written, so an interruption cannot lose them.
    pub preferences: Map<String, Value>,
    base: BTreeMap<String, Entry>,
    processed: BTreeMap<String, Incoming>,
    held: BTreeMap<String, Incoming>,
    missing: BTreeMap<String, BTreeSet<String>>,
    /// Local versions that lost to another device and are not kept as a copy.
    pub replaced: Vec<(String, Value)>,
}

fn kind(key: &str) -> &str {
    key.split_once(':').map_or(key, |(kind, _)| kind)
}
fn key(kind: &str, id: &Value) -> Option<String> {
    Some(format!("{kind}:{}", id.as_str()?))
}
/// CloudKit allows 255 plain characters, so unusual identifiers are replaced by a hash. The key
/// itself travels inside the record.
pub fn record_name(key: &str) -> String {
    let plain = key
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'-' | b'.'));
    if plain && key.len() <= 200 {
        key.into()
    } else {
        format!("{}_{}", kind(key), digest(key.as_bytes()))
    }
}
fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .take(16)
        .map(|b| format!("{b:02x}"))
        .collect()
}
pub fn payload(key: &str, value: &Value) -> String {
    json!({"key": key, "value": value}).to_string()
}

fn strings(value: &Value) -> BTreeSet<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(Into::into))
        .collect()
}
fn items<'a>(dataset: &'a Value, document: &str, list: &str) -> impl Iterator<Item = &'a Value> {
    dataset[document][list].as_array().into_iter().flatten()
}
/// Membership lists are sets, so they are sorted to make equal ones compare equal.
fn sort_set(value: &mut Value, field: &str) {
    if value[field].is_array() {
        value[field] = json!(strings(&value[field]));
    }
}

const LISTS: [(&str, &str, &str); 6] = [
    ("workout", "templates", "templates"),
    ("collection", "templates", "collections"),
    ("result", "history", "results"),
    ("exercise", "personal", "exercises"),
    ("session", "training", "sessions"),
    ("sessionResult", "training", "results"),
];

/// The part of the dataset that holds a record.
fn document(key: &str) -> &'static str {
    match kind(key) {
        "actuals" => "training",
        kind => LISTS
            .iter()
            .find(|(name, _, _)| *name == kind)
            .map_or("", |(_, document, _)| document),
    }
}

/// Splits a dataset, in the shape of a backup, into records.
pub fn records(dataset: &Value, missing: &BTreeMap<String, BTreeSet<String>>) -> Records {
    let mut records = Records::new();
    for (kind, document, list) in LISTS {
        for item in items(dataset, document, list) {
            let Some(key) = key(kind, &item["id"]) else {
                continue;
            };
            let mut item = item.clone();
            if kind == "collection" {
                let mut members = strings(&item["workoutIds"]);
                members.extend(missing.get(&key).into_iter().flatten().cloned());
                item["workoutIds"] = json!(members);
            }
            if kind == "session" {
                sort_set(&mut item, "collections");
            }
            records.insert(key, item);
        }
    }
    for (id, actuals) in dataset["training"]["actuals"]
        .as_object()
        .into_iter()
        .flatten()
    {
        records.insert(format!("actuals:{id}"), actuals.clone());
    }
    for (kind, key, field) in [
        ("favourites", FAVOURITES, "ids"),
        ("equipment", EQUIPMENT, "selection"),
    ] {
        if let Some(mut value) = dataset["preferences"][key]
            .as_str()
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        {
            sort_set(&mut value, field);
            records.insert(kind.into(), value);
        }
    }
    records
}

/// Puts records back into a dataset, keeping the order and everything that is not synced.
fn assemble(dataset: &Value, records: &Records) -> (Value, BTreeMap<String, BTreeSet<String>>) {
    let mut next = dataset.clone();
    let mut missing = BTreeMap::new();
    let present = |id: &String| records.contains_key(&format!("workout:{id}"));
    for (kind, document, list) in LISTS {
        let mut wanted: BTreeMap<&String, Value> = records
            .iter()
            .filter(|(key, _)| self::kind(key) == kind)
            .map(|(key, value)| (key, value.clone()))
            .collect();
        let mut merged = Vec::new();
        for item in items(dataset, document, list) {
            let taken = self::key(kind, &item["id"]).and_then(|key| wanted.remove(&key));
            if let Some(mut value) = taken {
                for field in ["workoutIds", "collections"] {
                    if value[field].is_array() {
                        value[field] = reorder(&item[field], &value[field]);
                    }
                }
                merged.push(value);
            }
        }
        let mut added: Vec<Value> = wanted.into_values().collect();
        added.sort_by_key(|value| value["completedAt"].as_u64());
        merged.extend(added);
        if kind == "collection" {
            for collection in &mut merged {
                let (here, absent): (Vec<_>, Vec<_>) = collection["workoutIds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str().map(String::from))
                    .partition(present);
                collection["workoutIds"] = json!(here);
                if let Some(key) = self::key(kind, &collection["id"]).filter(|_| !absent.is_empty())
                {
                    missing.insert(key, absent.into_iter().collect());
                }
            }
        }
        next[document][list] = Value::Array(merged);
    }
    let actuals: Map<String, Value> = records
        .iter()
        .filter_map(|(key, value)| Some((key.strip_prefix("actuals:")?.into(), value.clone())))
        .collect();
    next["training"]["actuals"] = Value::Object(actuals);
    for (kind, key, field) in [
        ("favourites", FAVOURITES, "ids"),
        ("equipment", EQUIPMENT, "selection"),
    ] {
        if let Some(value) = records.get(kind) {
            let before: Value = dataset["preferences"][key]
                .as_str()
                .and_then(|raw| serde_json::from_str(raw).ok())
                .unwrap_or_default();
            let mut value = value.clone();
            if value[field].is_array() {
                value[field] = reorder(&before[field], &value[field]);
            }
            if value != before {
                next["preferences"][key] = json!(value.to_string());
            }
        }
    }
    (next, missing)
}
/// `wanted` in the order of `before`, with additions at the end.
fn reorder(before: &Value, wanted: &Value) -> Value {
    let mut wanted = strings(wanted);
    let mut ordered: Vec<String> = before
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| wanted.take(v.as_str()?))
        .collect();
    ordered.extend(wanted);
    json!(ordered)
}

/// Checks a record with the rules of the file it belongs to and returns it as that file stores it.
fn validated(key: &str, value: Value) -> Result<Value, String> {
    let empty = json!({"version":1,"sessions":[],"results":[],"actuals":{},"recovery":null});
    let only = |mut list: Value| list[0].take();
    let checked = match kind(key) {
        "workout" => only(
            templates::normalize(json!({"version":2,"templates":[value],"collections":[]}))?
                ["templates"]
                .take(),
        ),
        "collection" => {
            // Its workouts may arrive later, so the members are checked as plain identifiers.
            let members = strings(&value["workoutIds"]);
            if value["workoutIds"].as_array().map(Vec::len) != Some(members.len())
                || members.iter().any(|id| id.is_empty() || id.len() > 120)
            {
                return Err("Invalid collection membership.".into());
            }
            let mut bare = value;
            bare["workoutIds"] = json!([]);
            let mut checked = only(
                templates::normalize(json!({"version":2,"templates":[],"collections":[bare]}))?
                    ["collections"]
                    .take(),
            );
            checked["workoutIds"] = json!(members);
            checked
        }
        "result" => {
            only(history::normalize(json!({"version":1,"results":[value]}))?["results"].take())
        }
        "exercise" => {
            exercises::validate_document(&json!({"version":1,"exercises":[value]}))?;
            value
        }
        "session" | "sessionResult" | "actuals" => {
            let mut document = empty;
            match kind(key) {
                "session" => document["sessions"] = json!([value]),
                "sessionResult" => document["results"] = json!([value]),
                _ => document["actuals"][&key["actuals:".len()..]] = value.clone(),
            }
            training::validate(&document)?;
            let mut value = value;
            if kind(key) == "session" {
                sort_set(&mut value, "collections");
            }
            value
        }
        "favourites" => exercises::favourites(value)?,
        "equipment" => exercises::equipment(value)?,
        _ => return Err("Unknown kind of record.".into()),
    };
    let identity = match kind(key) {
        "actuals" | "favourites" | "equipment" => Some(key.to_string()),
        kind => self::key(kind, &checked["id"]),
    };
    if identity.as_deref() != Some(key) {
        return Err("The record does not match its name.".into());
    }
    Ok(checked)
}
fn decode(name: &str, version: u32, payload: &str) -> Result<(String, Value), String> {
    if version > FORMAT {
        return Err("This record needs a newer version of NextRound.".into());
    }
    let mut wire: Value = serde_json::from_str(payload).map_err(|e| e.to_string())?;
    let key = wire["key"]
        .as_str()
        .ok_or("Missing record key")?
        .to_string();
    if record_name(&key) != name {
        return Err("The record does not match its name.".into());
    }
    let value = match wire["value"].take() {
        Value::Null => Value::Null,
        value => validated(&key, value)?,
    };
    Ok((key, value))
}

/// A set changed on both sides: additions and removals from either side all count.
fn merge_sets(base: &Value, local: &Value, remote: &Value) -> Value {
    let (base, local, remote) = (strings(base), strings(local), strings(remote));
    json!(local
        .union(&remote)
        .filter(|id| !base.contains(*id) || (local.contains(*id) && remote.contains(*id)))
        .collect::<BTreeSet<_>>())
}
fn merge_notes(local: &str, remote: &str) -> Option<String> {
    if remote.contains(local.trim()) {
        return Some(remote.into());
    }
    if local.contains(remote.trim()) {
        return Some(local.into());
    }
    Some(format!("{}\n\n{}", remote.trim_end(), local.trim_start()))
        .filter(|note| note.encode_utf16().count() <= NOTE_LIMIT)
}
fn merge_actuals(base: Option<&Value>, local: &Value, remote: &Value) -> (Value, bool) {
    let rows = |value: Option<&Value>| -> BTreeMap<(String, u64), Value> {
        value
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|row| {
                let id = (
                    row["exerciseId"].as_str()?.into(),
                    row["occurrence"].as_u64()?,
                );
                Some((id, row.clone()))
            })
            .collect()
    };
    let (base, local, remote) = (rows(base), rows(Some(local)), rows(Some(remote)));
    let mut lost = false;
    let ids: BTreeSet<_> = local.keys().chain(remote.keys()).collect();
    let merged: Vec<_> = ids
        .into_iter()
        .filter_map(|id| {
            let (b, l, r) = (base.get(id), local.get(id), remote.get(id));
            if l == b || l == r {
                r
            } else if r == b {
                l
            } else {
                lost |= l.is_some() && r.is_some();
                r.or(l)
            }
            .cloned()
        })
        .collect();
    (json!(merged), lost)
}

struct Merged {
    value: Value,
    /// The local version lost something that the merged one does not contain.
    lost: bool,
}
/// Both sides changed the same record. The version already in iCloud wins where they disagree.
fn merge(key: &str, base: Option<&Value>, local: &Value, remote: &Value) -> Merged {
    let none = Value::Null;
    let base_field = |field: &str| base.map_or(&none, |b| &b[field]);
    match kind(key) {
        "actuals" => {
            let (value, lost) = merge_actuals(base, local, remote);
            return Merged { value, lost };
        }
        "favourites" | "equipment" => {
            let field = if key == "favourites" {
                "ids"
            } else {
                "selection"
            };
            let mut value = remote.clone();
            if local[field].is_array() && remote[field].is_array() {
                value[field] = merge_sets(base_field(field), &local[field], &remote[field]);
            }
            return Merged { value, lost: false };
        }
        _ => {}
    }
    let (Some(l), Some(r)) = (local.as_object(), remote.as_object()) else {
        return Merged {
            value: remote.clone(),
            lost: true,
        };
    };
    let mut value = Map::new();
    let mut lost = false;
    for field in l.keys().chain(r.keys()).collect::<BTreeSet<_>>() {
        let (b, l, r) = (base.and_then(|b| b.get(field)), l.get(field), r.get(field));
        let merged = if l == b || l == r {
            r.cloned()
        } else if r == b {
            l.cloned()
        } else if matches!(field.as_str(), "workoutIds" | "collections") {
            let empty = json!([]);
            Some(merge_sets(
                b.unwrap_or(&empty),
                l.unwrap_or(&empty),
                r.unwrap_or(&empty),
            ))
        } else if field == "favourite" {
            Some(json!(true))
        } else if field == "note" {
            let text = |v: Option<&Value>| v.and_then(Value::as_str).unwrap_or("").to_string();
            let note = merge_notes(&text(l), &text(r));
            lost |= note.is_none();
            note.map_or_else(|| r.cloned(), |note| Some(json!(note)))
        } else {
            lost = true;
            r.cloned()
        };
        if let Some(merged) = merged {
            value.insert(field.clone(), merged);
        }
    }
    // Fields can depend on each other, so a combination that breaks the rules is not used.
    match validated(key, Value::Object(value)) {
        Ok(value) => Merged { value, lost },
        Err(_) => Merged {
            value: remote.clone(),
            lost: true,
        },
    }
}

fn shorten(name: &str, suffix: &str, limit: usize) -> String {
    let room = limit - suffix.encode_utf16().count();
    let mut used = 0;
    let kept: String = name
        .chars()
        .take_while(|c| {
            used += c.len_utf16();
            used <= room
        })
        .collect();
    format!("{}{suffix}", kept.trim_end())
}
/// The local version as a separate item. Its identity comes from its content, so repeating an
/// interrupted sync does not add a second copy.
fn copy(key: &str, local: &Value) -> Option<(String, Value)> {
    let kind = kind(key);
    if !matches!(kind, "workout" | "session" | "exercise") {
        return None;
    }
    let mark = &digest(payload(key, local).as_bytes())[..12];
    let prefix = if kind == "exercise" { "personal:" } else { "" };
    let mut value = local.clone();
    value["id"] = json!(format!("{prefix}copy-{mark}"));
    value["name"] = json!(shorten(local["name"].as_str()?, " (other version)", 120));
    let key = self::key(kind, &value["id"])?;
    Some((key.clone(), validated(&key, value).ok()?))
}
/// Two devices can each create a collection with the same name, but names must be unique. Every
/// device renames the same one, so they agree without another exchange.
fn separate_collection_names(records: &mut Records) {
    let mut names = BTreeSet::new();
    let keys: Vec<_> = records
        .keys()
        .filter(|key| kind(key) == "collection")
        .cloned()
        .collect();
    for key in keys {
        let Some(name) = records[&key]["name"].as_str().map(String::from) else {
            continue;
        };
        let mut unique = name.clone();
        let mut number = 2;
        while !names.insert(templates::normalized_name(&unique)) {
            unique = shorten(&name, &format!(" ({number})"), 80);
            number += 1;
        }
        if unique != name {
            if let Some(record) = records.get_mut(&key) {
                record["name"] = json!(unique);
            }
        }
    }
}

impl Default for State {
    fn default() -> Self {
        Self {
            version: 1,
            account: None,
            engine: None,
            zone: false,
            synced_at: None,
            base: BTreeMap::new(),
            inbox: BTreeMap::new(),
            held: BTreeMap::new(),
            missing: BTreeMap::new(),
        }
    }
}
impl State {
    /// Forgets the shared history, so the next sync combines both sides as if for the first time.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    fn local(&self, dataset: &Value) -> Records {
        let mut records = records(dataset, &self.missing);
        // The app never removes these settings; if they are gone, web storage was lost.
        for key in ["favourites", "equipment"] {
            if let (false, Some(entry)) = (records.contains_key(key), self.base.get(key)) {
                records.insert(key.into(), entry.value.clone());
            }
        }
        records
    }
    /// Combines everything received with the current data. Nothing changes until `finish`.
    pub fn plan(&self, dataset: &Value) -> Plan {
        let mut base = self.base.clone();
        let mut local = self.local(dataset);
        let mut held = BTreeMap::new();
        let mut replaced = Vec::new();
        // An updated app may be able to read what an older one set aside.
        let mut waiting = self.held.clone();
        waiting.extend(self.inbox.clone());
        for (name, incoming) in waiting {
            let (key, remote, tag) = match &incoming {
                Incoming::Deleted => {
                    let Some(key) = base.keys().find(|key| record_name(key) == name).cloned()
                    else {
                        continue;
                    };
                    let agreed = base.remove(&key).map(|entry| entry.value);
                    // An edit made here meanwhile is kept and sent again.
                    if local.get(&key) == agreed.as_ref() {
                        local.remove(&key);
                    }
                    continue;
                }
                Incoming::Saved {
                    version,
                    payload,
                    tag,
                } => match decode(&name, *version, payload) {
                    Ok((key, value)) => (key, value, tag.clone()),
                    Err(_) => {
                        held.insert(name, incoming);
                        continue;
                    }
                },
            };
            let agreed = base.get(&key).map(|entry| &entry.value);
            let agreed = agreed.filter(|value| !value.is_null()).cloned();
            let mine = local.get(&key).cloned();
            let theirs = Some(remote.clone()).filter(|value| !value.is_null());
            let next = if mine == agreed {
                theirs
            } else if agreed == theirs {
                mine
            } else {
                match (mine, theirs) {
                    // Deleted on one side and edited on the other: the edit is kept.
                    (mine, None) => mine,
                    (None, theirs) => theirs,
                    (Some(mine), Some(theirs)) if mine == theirs => Some(theirs),
                    (Some(mine), Some(theirs)) => {
                        let merged = merge(&key, agreed.as_ref(), &mine, &theirs);
                        if merged.lost {
                            match copy(&key, &mine) {
                                Some((key, value)) => {
                                    local.insert(key, value);
                                }
                                None => replaced.push((key.clone(), mine)),
                            }
                        }
                        Some(merged.value)
                    }
                }
            };
            match next {
                Some(value) => local.insert(key.clone(), value),
                None => local.remove(&key),
            };
            base.insert(key, Entry { value: remote, tag });
        }
        separate_collection_names(&mut local);
        let (next, missing) = assemble(dataset, &local);
        let mut processed = self.inbox.clone();
        let mut preferences = Map::new();
        for (kind, key) in [("favourites", FAVOURITES), ("equipment", EQUIPMENT)] {
            let value = &next["preferences"][key];
            if *value != dataset["preferences"][key] {
                preferences.insert(key.into(), value.clone());
                processed.remove(kind);
                match self.base.get(kind) {
                    Some(entry) => base.insert(kind.into(), entry.clone()),
                    None => base.remove(kind),
                };
            }
        }
        Plan {
            dataset: next,
            preferences,
            base,
            processed,
            held,
            missing,
            replaced,
        }
    }
    /// Accepts a plan after its dataset has been stored. Anything received meanwhile stays queued.
    pub fn finish(&mut self, plan: Plan) {
        self.base = plan.base;
        self.missing = plan.missing;
        self.held = plan.held;
        self.inbox
            .retain(|name, incoming| plan.processed.get(name) != Some(incoming));
    }
    /// What iCloud does not have yet, by record name. `null` is a deletion.
    pub fn outbox(&self, dataset: &Value) -> BTreeMap<String, (String, Value)> {
        let local = self.local(dataset);
        let mut outbox = BTreeMap::new();
        for (key, value) in &local {
            if self.base.get(key).map(|entry| &entry.value) != Some(value) {
                outbox.insert(record_name(key), (key.clone(), value.clone()));
            }
        }
        for (key, entry) in &self.base {
            if !local.contains_key(key) && !entry.value.is_null() {
                outbox.insert(record_name(key), (key.clone(), Value::Null));
            }
        }
        // Settle these first; sending now would replace what has not been read.
        outbox.retain(|name, _| !self.held.contains_key(name) && !self.inbox.contains_key(name));
        outbox
    }
    pub fn tag(&self, key: &str) -> Option<&str> {
        self.base.get(key).map(|entry| entry.tag.as_str())
    }
    pub fn receive(&mut self, name: String, incoming: Incoming) {
        // Content that both sides already agree on only brings a new tag. Kept waiting, it could
        // later undo an edit made here and sent in the meantime.
        if let (
            false,
            Incoming::Saved {
                version,
                payload,
                tag,
            },
        ) = (
            self.inbox.contains_key(&name) || self.held.contains_key(&name),
            &incoming,
        ) {
            if let Ok((key, value)) = decode(&name, *version, payload) {
                if let Some(entry) = self.base.get_mut(&key).filter(|e| e.value == value) {
                    entry.tag.clone_from(tag);
                    return;
                }
            }
        }
        self.inbox.insert(name, incoming);
    }
    /// iCloud stored this payload, which may already differ from the current data.
    pub fn sent(&mut self, payload: &str, tag: String) {
        if let Ok(mut wire) = serde_json::from_str::<Value>(payload) {
            if let Some(key) = wire["key"].as_str().map(String::from) {
                let value = wire["value"].take();
                self.base.insert(key, Entry { value, tag });
            }
        }
    }
    /// iCloud no longer has a record that was about to be replaced, so it is created again.
    pub fn vanished(&mut self, name: &str) {
        self.base.retain(|key, _| record_name(key) != name);
    }
    /// Brings back what iCloud has instead of deleting it there, for the given documents. Used when
    /// a file went missing, which nobody would do on purpose.
    pub fn keep_missing(&mut self, dataset: &Value, documents: &[&str]) {
        let local = self.local(dataset);
        let absent: Vec<_> = self
            .base
            .iter()
            .filter(|(key, entry)| {
                !local.contains_key(*key)
                    && !entry.value.is_null()
                    && documents.contains(&document(key))
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in absent {
            if let Some(Entry { value, tag }) = self.base.remove(&key) {
                // Something newer may already be waiting.
                self.inbox
                    .entry(record_name(&key))
                    .or_insert(Incoming::Saved {
                        version: FORMAT,
                        payload: payload(&key, &value),
                        tag,
                    });
            }
        }
    }
}

#[cfg(test)]
#[path = "sync_test.rs"]
mod tests;
