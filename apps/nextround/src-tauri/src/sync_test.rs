use super::*;

fn config() -> Value {
    json!({"type":"emom","minutes":1,"leadInSeconds":0,"warningSeconds":0,
        "exercises":[{"id":"squat","name":"Squat","description":null}]})
}
fn workout(id: &str, name: &str) -> Value {
    json!({"id":id,"name":name,"config":config()})
}
fn collection(id: &str, name: &str, members: &[&str]) -> Value {
    json!({"id":id,"name":name,"workoutIds":members})
}
fn result(id: &str, at: u64, note: &str) -> Value {
    json!({"id":id,"completedAt":at,"elapsedMs":60000,"config":config(),"checkedExerciseIds":[],"note":note})
}
fn empty() -> Value {
    json!({
        "templates":{"version":2,"templates":[],"collections":[]},
        "history":{"version":1,"results":[]},
        "personal":{"version":1,"exercises":[]},
        "training":{"version":1,"sessions":[],"results":[],"actuals":{},"recovery":null},
        "preferences":{}
    })
}
fn with(workouts: Vec<Value>, collections: Vec<Value>) -> Value {
    let mut dataset = empty();
    dataset["templates"]["templates"] = json!(workouts);
    dataset["templates"]["collections"] = json!(collections);
    dataset
}

/// iCloud as seen by the app: it refuses to replace a version the sender has not seen.
#[derive(Default)]
struct Cloud {
    records: BTreeMap<String, String>,
    log: Vec<(String, Incoming)>,
    changes: u32,
}
struct Device {
    state: State,
    data: Value,
    seen: usize,
    settings_pending: bool,
}
impl Device {
    fn new(data: Value) -> Self {
        Self {
            state: State::default(),
            data,
            seen: 0,
            settings_pending: false,
        }
    }
    fn fetch(&mut self, cloud: &Cloud) {
        for (name, incoming) in &cloud.log[self.seen..] {
            self.state.receive(name.clone(), incoming.clone());
        }
        self.seen = cloud.log.len();
    }
    fn apply(&mut self) -> Vec<(String, Value)> {
        let plan = self.state.plan(&self.data);
        self.data = plan.dataset.clone();
        self.settings_pending = !plan.preferences.is_empty();
        let replaced = plan.replaced.clone();
        self.state.finish(plan);
        // The state must survive being written to disk at any point.
        self.state = serde_json::from_str(&serde_json::to_string(&self.state).unwrap()).unwrap();
        replaced
    }
    fn send(&mut self, cloud: &mut Cloud) {
        for (name, (key, value)) in self.state.outbox(&self.data) {
            let known = self.state.tag(&key).map(String::from);
            let current = cloud.records.get(&name).cloned();
            if current != known {
                continue;
            }
            cloud.changes += 1;
            let tag = cloud.changes.to_string();
            let payload = payload(&key, &value);
            cloud.records.insert(name.clone(), tag.clone());
            let incoming = Incoming::Saved {
                version: FORMAT,
                payload: payload.clone(),
                tag: tag.clone(),
            };
            cloud.log.push((name, incoming));
            self.state.sent(&payload, tag);
        }
    }
    fn sync(&mut self, cloud: &mut Cloud) -> Vec<(String, Value)> {
        self.fetch(cloud);
        let replaced = self.apply();
        // The web view stores its settings and syncs again.
        if self.settings_pending {
            self.apply();
            assert!(!self.settings_pending);
        }
        self.send(cloud);
        replaced
    }
    fn workouts(&self) -> Vec<&str> {
        items(&self.data, "templates", "templates")
            .map(|w| w["name"].as_str().unwrap())
            .collect()
    }
}
fn settle(cloud: &mut Cloud, devices: &mut [&mut Device]) {
    for _ in 0..4 {
        for device in devices.iter_mut() {
            device.sync(cloud);
        }
    }
    let expected = records(&devices[0].data, &devices[0].state.missing);
    for device in devices.iter() {
        assert_eq!(records(&device.data, &device.state.missing), expected);
        assert!(device.state.outbox(&device.data).is_empty());
        assert!(device.state.inbox.is_empty());
    }
}
fn pair(data: Value) -> (Cloud, Device, Device) {
    let (mut cloud, mut a, mut b) = (Cloud::default(), Device::new(data), Device::new(empty()));
    settle(&mut cloud, &mut [&mut a, &mut b]);
    (cloud, a, b)
}

#[test]
fn everything_people_create_reaches_another_device_and_device_state_does_not() {
    let mut data = with(
        vec![workout("w1", "One"), workout("w2", "Two")],
        vec![collection("c1", "Mornings", &["w2", "w1"])],
    );
    data["history"]["results"] = json!([result("r1", 1000, "Felt good")]);
    data["training"]["actuals"]["r1"] = json!([{"exerciseId":"squat","occurrence":0,"reps":12}]);
    let session = json!({"id":"s1","name":"Saturday","favourite":true,"collections":["Mornings"],
        "blocks":[{"id":"b1","name":"Main","config":config(),"restSeconds":30,"advance":"automatic"}]});
    data["training"]["sessions"] = json!([session]);
    data["training"]["results"] = json!([{"id":"t1","session":session,"completedAt":2000,"note":"Together",
        "blocks":[{"blockId":"b1","status":"complete","elapsedMs":60000,"checkedIds":["squat"],
            "completedMovements":0,"partialValue":0,
            "actuals":[{"exerciseId":"squat","occurrence":0,"reps":12,"load":20.5,"loadUnit":"kg"}]}]}]);
    data["personal"]["exercises"] = json!([{"id":"personal:a","name":"My squat","description":"Deep",
        "category":"Squats","equipment":[],"targetAreas":["legs"],"supportedUnits":["reps"],"archived":true}]);
    data["training"]["recovery"] = json!({"id":"on this device"});
    data["preferences"][FAVOURITES] =
        json!(json!({"version":1,"ids":["squat","plank"]}).to_string());
    data["preferences"][EQUIPMENT] = json!(json!({"version":1,"selection":["rower"]}).to_string());
    data["preferences"]["nextround.preferences.v1"] = json!("{\"automatic\":false}");
    let (_, a, b) = pair(data.clone());
    // The original keeps its own order and is otherwise untouched.
    assert_eq!(a.data["templates"], data["templates"]);
    assert_eq!(a.data["preferences"], data["preferences"]);
    assert_eq!(b.workouts(), ["One", "Two"]);
    assert_eq!(b.data["history"], data["history"]);
    assert_eq!(b.data["training"]["actuals"], data["training"]["actuals"]);
    assert_eq!(b.data["training"]["sessions"], data["training"]["sessions"]);
    assert_eq!(b.data["training"]["results"], data["training"]["results"]);
    assert_eq!(b.data["personal"], data["personal"]);
    assert_eq!(b.data["training"]["recovery"], Value::Null);
    assert_eq!(b.data["preferences"].as_object().unwrap().len(), 2);
}
#[test]
fn a_first_sync_combines_both_libraries() {
    let mut cloud = Cloud::default();
    let mut a = Device::new(with(vec![workout("w1", "Mac")], vec![]));
    let mut b = Device::new(with(vec![workout("w2", "Phone")], vec![]));
    settle(&mut cloud, &mut [&mut a, &mut b]);
    assert_eq!(a.workouts(), ["Mac", "Phone"]);
    assert_eq!(b.workouts(), ["Phone", "Mac"]);
}
#[test]
fn deletions_travel_but_never_remove_an_edit() {
    let (mut cloud, mut a, mut b) = pair(with(
        vec![workout("w1", "One"), workout("w2", "Two")],
        vec![],
    ));
    a.data["templates"]["templates"] = json!([workout("w1", "One")]);
    settle(&mut cloud, &mut [&mut a, &mut b]);
    assert_eq!(b.workouts(), ["One"]);
    for deleted_first in [true, false] {
        let (mut cloud, mut a, mut b) = pair(with(vec![workout("w1", "One")], vec![]));
        a.data["templates"]["templates"] = json!([]);
        b.data["templates"]["templates"] = json!([workout("w1", "Edited")]);
        if deleted_first {
            settle(&mut cloud, &mut [&mut a, &mut b]);
        } else {
            settle(&mut cloud, &mut [&mut b, &mut a]);
        }
        assert_eq!(a.workouts(), ["Edited"]);
    }
}
#[test]
fn edits_to_different_parts_are_combined() {
    let (mut cloud, mut a, mut b) = pair(with(
        vec![
            workout("w1", "One"),
            workout("w2", "Two"),
            workout("w3", "Three"),
        ],
        vec![collection("c1", "Mornings", &["w1", "w2"])],
    ));
    a.data["templates"]["templates"][0]["name"] = json!("Renamed");
    a.data["templates"]["collections"][0]["workoutIds"] = json!(["w1", "w2", "w3"]);
    b.data["templates"]["templates"][0]["favourite"] = json!(true);
    b.data["templates"]["collections"][0]["workoutIds"] = json!(["w2"]);
    settle(&mut cloud, &mut [&mut a, &mut b]);
    assert_eq!(a.data["templates"]["templates"][0]["name"], "Renamed");
    assert_eq!(a.data["templates"]["templates"][0]["favourite"], true);
    assert_eq!(
        strings(&a.data["templates"]["collections"][0]["workoutIds"]),
        BTreeSet::from(["w2".into(), "w3".into()])
    );
}
#[test]
fn a_real_conflict_keeps_both_workouts_once() {
    let (mut cloud, mut a, mut b) = pair(with(vec![workout("w1", "One")], vec![]));
    a.data["templates"]["templates"][0]["name"] = json!("From Mac");
    b.data["templates"]["templates"][0]["name"] = json!("From phone");
    a.sync(&mut cloud);
    b.fetch(&cloud);
    // An interruption after the data was stored but before the state was: the plan runs again.
    b.data = b.state.plan(&b.data).dataset;
    settle(&mut cloud, &mut [&mut b, &mut a]);
    assert_eq!(a.workouts(), ["From Mac", "From phone (other version)"]);
    let long = "é".repeat(120);
    let (_, value) = copy("workout:w1", &workout("w1", &long)).unwrap();
    assert_eq!(value["name"].as_str().unwrap().encode_utf16().count(), 120);
}
#[test]
fn notes_and_recorded_performance_are_combined() {
    let mut data = empty();
    data["history"]["results"] = json!([result("r1", 1000, "")]);
    let (mut cloud, mut a, mut b) = pair(data);
    a.data["history"]["results"][0]["note"] = json!("Heavy");
    b.data["history"]["results"][0]["note"] = json!("Slept badly");
    a.data["training"]["actuals"]["r1"] = json!([{"exerciseId":"squat","occurrence":0,"reps":12}]);
    b.data["training"]["actuals"]["r1"] = json!([{"exerciseId":"squat","occurrence":1,"reps":9}]);
    settle(&mut cloud, &mut [&mut a, &mut b]);
    assert_eq!(
        a.data["history"]["results"][0]["note"],
        "Heavy\n\nSlept badly"
    );
    assert_eq!(
        b.data["training"]["actuals"]["r1"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    // Too long to combine: the version already in iCloud stays and the other one is reported.
    let (x, y) = ("x".repeat(1500), "y".repeat(1500));
    a.data["history"]["results"][0]["note"] = json!(x);
    b.data["history"]["results"][0]["note"] = json!(y);
    a.sync(&mut cloud);
    let replaced = b.sync(&mut cloud);
    assert_eq!(replaced[0].1["note"], y);
    assert_eq!(b.data["history"]["results"][0]["note"], x);
}
#[test]
fn collections_with_the_same_name_stay_apart() {
    let mut cloud = Cloud::default();
    let mut a = Device::new(with(vec![], vec![collection("c1", "Mornings", &[])]));
    let mut b = Device::new(with(vec![], vec![collection("c2", "mornings ", &[])]));
    settle(&mut cloud, &mut [&mut a, &mut b]);
    let names: BTreeSet<_> = items(&a.data, "templates", "collections")
        .map(|c| c["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(names.len(), 2);
    templates::normalize(a.data["templates"].clone()).unwrap();
}
#[test]
fn a_collection_waits_for_workouts_that_arrive_later() {
    let mut b = Device::new(empty());
    let saved = |key: &str, value: Value| Incoming::Saved {
        version: FORMAT,
        payload: payload(key, &value),
        tag: "t".into(),
    };
    let members = saved("collection:c1", collection("c1", "Mornings", &["w1"]));
    b.state.receive("collection:c1".into(), members);
    b.apply();
    assert_eq!(
        b.data["templates"]["collections"][0]["workoutIds"],
        json!([])
    );
    assert!(b.state.outbox(&b.data).is_empty());
    b.state.receive(
        "workout:w1".into(),
        saved("workout:w1", workout("w1", "One")),
    );
    b.apply();
    assert_eq!(
        b.data["templates"]["collections"][0]["workoutIds"],
        json!(["w1"])
    );
    assert!(b.state.outbox(&b.data).is_empty());
}
#[test]
fn unreadable_records_are_kept_and_never_replaced() {
    let (_, _, mut b) = pair(with(vec![workout("w1", "One")], vec![]));
    let newer = |version| Incoming::Saved {
        version,
        payload: payload("workout:w1", &workout("w1", "Newer")),
        tag: "9".into(),
    };
    let mut invalid = workout("w1", "Broken");
    invalid["config"]["minutes"] = json!(0);
    for incoming in [
        newer(FORMAT + 1),
        Incoming::Saved {
            version: FORMAT,
            payload: payload("workout:w1", &invalid),
            tag: "8".into(),
        },
        Incoming::Saved {
            version: FORMAT,
            payload: payload("workout:other", &workout("other", "Wrong name")),
            tag: "7".into(),
        },
        Incoming::Saved {
            version: FORMAT,
            payload: "not json".into(),
            tag: "6".into(),
        },
    ] {
        b.state.receive("workout:w1".into(), incoming);
        b.apply();
        assert_eq!(b.workouts(), ["One"]);
        assert_eq!(b.state.held.len(), 1);
        b.data["templates"]["templates"][0]["favourite"] = json!(true);
        assert!(b.state.outbox(&b.data).is_empty());
    }
    // An update that can read it picks it up without another download.
    b.state.held.insert("workout:w1".into(), newer(FORMAT));
    b.apply();
    assert_eq!(b.workouts(), ["Newer"]);
    assert!(b.state.held.is_empty());
}
#[test]
fn changes_made_while_syncing_are_not_lost() {
    let (mut cloud, mut a, mut b) = pair(with(vec![workout("w1", "One")], vec![]));
    a.data["templates"]["templates"][0]["name"] = json!("Two");
    let (key, value) = a.state.outbox(&a.data)["workout:w1"].clone();
    // Edited again between sending and the answer.
    a.data["templates"]["templates"][0]["name"] = json!("Three");
    let tag = "100".to_string();
    let incoming = Incoming::Saved {
        version: FORMAT,
        payload: payload(&key, &value),
        tag: tag.clone(),
    };
    cloud.records.insert("workout:w1".into(), tag.clone());
    cloud.log.push(("workout:w1".into(), incoming));
    a.state.sent(&payload(&key, &value), tag);
    assert_eq!(a.state.outbox(&a.data).len(), 1);
    // Something received between planning and storing stays queued.
    let plan = b.state.plan(&b.data);
    b.fetch(&cloud);
    b.state.finish(plan);
    assert!(!b.state.inbox.is_empty());
    settle(&mut cloud, &mut [&mut a, &mut b]);
    assert_eq!(b.workouts(), ["Three"]);
}
#[test]
fn lost_web_storage_or_files_are_not_treated_as_deletions() {
    let mut data = with(vec![workout("w1", "One")], vec![]);
    data["preferences"][FAVOURITES] = json!(json!({"version":1,"ids":["squat"]}).to_string());
    let (_, mut a, _) = pair(data);
    a.data["preferences"] = json!({});
    assert!(a.state.outbox(&a.data).is_empty());
    a.apply();
    assert!(a.data["preferences"][FAVOURITES]
        .as_str()
        .unwrap()
        .contains("squat"));
    a.data["templates"]["templates"] = json!([]);
    a.state.keep_missing(&a.data, &["history"]);
    assert_eq!(a.state.outbox(&a.data).len(), 1);
    a.state.keep_missing(&a.data, &["templates"]);
    a.apply();
    assert_eq!(a.workouts(), ["One"]);
    assert!(a.state.outbox(&a.data).is_empty());
}
#[test]
fn a_restored_backup_is_what_every_device_ends_up_with() {
    let (mut cloud, mut a, mut b) = pair(with(vec![workout("w1", "Old")], vec![]));
    let backup = a.data.clone();
    a.data = with(vec![workout("w1", "New"), workout("w2", "Later")], vec![]);
    settle(&mut cloud, &mut [&mut a, &mut b]);
    a.data = backup;
    settle(&mut cloud, &mut [&mut a, &mut b]);
    assert_eq!(b.workouts(), ["Old"]);
}
#[test]
fn a_deleted_item_can_be_created_again() {
    let (mut cloud, mut a, mut b) = pair(with(vec![workout("w1", "One")], vec![]));
    a.data["templates"]["templates"] = json!([]);
    settle(&mut cloud, &mut [&mut a, &mut b]);
    assert!(b.workouts().is_empty());
    b.data["templates"]["templates"] = json!([workout("w1", "Again")]);
    settle(&mut cloud, &mut [&mut a, &mut b]);
    assert_eq!(a.workouts(), ["Again"]);
}
#[test]
fn starting_over_combines_without_duplicates() {
    let (mut cloud, mut a, mut b) = pair(with(vec![workout("w1", "One")], vec![]));
    a.state.reset();
    a.seen = 0;
    settle(&mut cloud, &mut [&mut a, &mut b]);
    assert_eq!(a.workouts(), ["One"]);
}
#[test]
fn unusual_identifiers_get_a_safe_record_name() {
    assert_eq!(record_name("workout:a-1"), "workout:a-1");
    for key in ["workout:ä b", &format!("workout:{}", "x".repeat(300))] {
        let name = record_name(key);
        assert!(name.len() < 60 && name.is_ascii());
        let kind_only = name.starts_with("workout_");
        assert!(kind_only);
    }
}
#[test]
fn random_edits_always_converge() {
    // A small fixed generator keeps failures repeatable.
    let mut seed = 7u64;
    let mut random = move |n: u64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) % n
    };
    for round in 0..60 {
        let mut cloud = Cloud::default();
        let mut devices = [
            Device::new(empty()),
            Device::new(empty()),
            Device::new(empty()),
        ];
        for step in 0..30 {
            let device = &mut devices[random(3) as usize];
            let id = format!("w{}", random(4));
            let name = format!("Name {round} {step}");
            let list = device.data["templates"]["templates"]
                .as_array_mut()
                .unwrap();
            let at = list.iter().position(|w| w["id"] == id.as_str());
            match (random(6), at) {
                (0..=1, None) => list.push(workout(&id, &name)),
                (0..=1, Some(at)) => list[at]["name"] = json!(name),
                (2, Some(at)) => {
                    list.remove(at);
                    for c in device.data["templates"]["collections"]
                        .as_array_mut()
                        .unwrap()
                    {
                        let mut members = strings(&c["workoutIds"]);
                        members.remove(&id);
                        c["workoutIds"] = json!(members);
                    }
                }
                (3, at) => {
                    let member: Vec<_> = at.map(|_| id.as_str()).into_iter().collect();
                    let c = collection(&format!("c{}", random(2)), "Shared", &member);
                    let others = device.data["templates"]["collections"]
                        .as_array_mut()
                        .unwrap();
                    if others.is_empty() {
                        others.push(c);
                    } else {
                        others[0]["workoutIds"] = c["workoutIds"].clone();
                    }
                }
                _ => {
                    device.sync(&mut cloud);
                }
            }
        }
        let [a, b, c] = &mut devices;
        settle(&mut cloud, &mut [a, b, c]);
        templates::normalize(devices[0].data["templates"].clone()).unwrap();
    }
}
#[test]
fn a_repeated_old_version_does_not_undo_an_edit_that_was_sent_meanwhile() {
    let mut cloud = Cloud::default();
    let mut a = Device::new(with(vec![workout("w1", "First")], vec![]));
    a.sync(&mut cloud);
    let (name, first) = cloud.log[0].clone();
    // The edit is on its way when a workout starts, so nothing received is applied for a while.
    a.data = with(vec![workout("w1", "Second")], vec![]);
    let (key, value) = a.state.outbox(&a.data)[&name].clone();
    a.state.receive(name.clone(), first);
    assert!(a.state.outbox(&a.data).contains_key(&name));
    a.state.sent(&payload(&key, &value), "2".into());
    a.apply();
    assert_eq!(a.workouts(), ["Second"]);
    assert!(a.state.outbox(&a.data).is_empty());
}
