mod support;
use autoapi::{Adapter, AdapterStore};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};
use support::{GREENHOUSE, MIXER, Session};
use tempfile::tempdir;

fn start(app: &str, dir: &Path, revision: u8) -> Session {
    Session::start(
        Command::new(app)
            .arg("--store")
            .arg(dir)
            .arg("--revision")
            .arg(revision.to_string()),
    )
}

#[test]
fn separate_processes_recheck_and_transfer_only_compatible_links() {
    let dir = tempdir().unwrap();
    for (app, changed, added, value) in [
        (MIXER, "bass", "reverb", -7),
        (GREENHOUSE, "vent", "shade", 72),
    ] {
        let mut v2 = start(app, dir.path(), 2);
        assert_eq!(v2.status()["adaptation"]["learning_frames"], 9);
        v2.finish();
        let mut v4 = start(app, dir.path(), 4);
        let report = v4.status();
        assert_eq!(report["adaptation"]["retrained"], json!([changed]));
        assert_eq!(report["adaptation"]["learning_frames"], 3);
        v4.write(changed, value, true);
        v4.update(5);
        assert_eq!(v4.status()["adaptation"]["added"], json!([added]));
        v4.finish();

        let mut v5 = start(app, dir.path(), 5);
        let report = v5.status();
        assert_eq!(report["version"], 5);
        assert_eq!(report["adaptation"]["learning_frames"], 0);
        assert_eq!(report["adaptation"]["probe_calls"], 64);
        assert_eq!(report["adaptation"]["reused"].as_array().unwrap().len(), 4);
        // Only the adapter persists, never the application's data.
        assert_eq!(v5.read(changed)["value"], 0);
        v5.write(changed, value, true);
        assert_eq!(v5.read(changed)["value"], value);
        v5.finish();
    }
}

#[test]
fn bad_update_does_not_replace_checkpoint_or_active_host() {
    let dir = tempdir().unwrap();
    let mut host = start(MIXER, dir.path(), 4);
    let status = host.status();
    let path = dir.path().join("mixer.adapter.json");
    let bytes = fs::read(&path).unwrap();
    assert!(host.call(json!({"update":3}))["error"].is_string());
    assert_eq!(host.status(), status);
    assert_eq!(fs::read(&path).unwrap(), bytes);
    host.finish();
    let failed = Command::new(MIXER)
        .arg("--store")
        .arg(dir.path())
        .args(["--revision", "3"])
        .output()
        .unwrap();
    assert!(!failed.status.success());
    assert_eq!(fs::read(&path).unwrap(), bytes);

    // A cached revision cannot opt the host into additional callbacks.
    let mut default_host = Session::start(Command::new(MIXER).arg("--store").arg(dir.path()));
    assert_eq!(default_host.status()["version"], 1);
    default_host.write("bass", 5, false);
    default_host.finish();
}

#[test]
fn failed_save_keeps_serving_old_adapter() {
    let dir = tempdir().unwrap();
    let live = dir.path().join("live");
    let old = dir.path().join("backup");
    let mut host = start(GREENHOUSE, &live, 2);
    let status = host.status();
    host.write("vent", 70, true);
    fs::rename(&live, &old).unwrap();
    fs::write(&live, b"not a directory").unwrap();
    assert!(
        host.call(json!({"update":4}))["error"]
            .as_str()
            .unwrap()
            .contains("save failed")
    );
    assert_eq!(host.status(), status);
    assert_eq!(host.read("vent")["value"], 70);
    host.write("vent", 72, false);
    fs::remove_file(&live).unwrap();
    fs::rename(&old, &live).unwrap();
    host.update(4);
    host.write("vent", 72, true);
    host.finish();
    assert_eq!(
        AdapterStore::open(&live, "greenhouse").unwrap().revision(),
        Some(4)
    );
}

#[test]
fn invalid_checkpoints_and_conflicting_writers_are_rejected() {
    let dir = tempdir().unwrap();
    let mut host = start(MIXER, dir.path(), 4);
    host.status();
    assert!(AdapterStore::open(dir.path(), "mixer").is_err());
    assert!(AdapterStore::open(dir.path(), "../x").is_err());
    host.finish();
    let path = dir.path().join("mixer.adapter.json");
    let original = fs::read(&path).unwrap();
    for (field, replacement) in [
        ("/format", json!(99)),
        ("/application", json!("greenhouse")),
        ("/links/0/contact", json!("Disputed")),
        ("/links/0/writer", json!("tone")),
        ("/links/0/slope", json!(0)),
        ("/links", json!([])),
    ] {
        let mut data: Value = serde_json::from_slice(&original).unwrap();
        *data.pointer_mut(field).unwrap() = replacement;
        let bytes = serde_json::to_vec(&data).unwrap();
        fs::write(&path, &bytes).unwrap();
        assert!(AdapterStore::open(dir.path(), "mixer").is_err(), "{field}");
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    fs::write(&path, b"{").unwrap();
    assert!(AdapterStore::open(dir.path(), "mixer").is_err());
    fs::write(&path, &original).unwrap();
    let mut store = AdapterStore::open(dir.path(), "mixer").unwrap();
    assert!(store.save(5, &Adapter::default()).is_err());
    assert_eq!(store.revision(), Some(4));
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn wrong_cached_transform_is_retrained_even_on_the_same_revision() {
    let dir = tempdir().unwrap();
    start(GREENHOUSE, dir.path(), 4).finish();
    let path = dir.path().join("greenhouse.adapter.json");
    let mut data: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let link = data["links"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|l| l["reader"] == "vent")
        .unwrap();
    link["slope"] = json!(1000);
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut host = start(GREENHOUSE, dir.path(), 4);
    assert_eq!(host.status()["adaptation"]["retrained"], json!(["vent"]));
    host.write("vent", 72, true);
    assert_eq!(host.read("vent")["value"], 72);
    host.finish();
}

#[test]
fn revoking_all_writes_persists_no_callable_or_contact() {
    use autoapi::{Reply, Request, Signature, adaptive_host};
    #[derive(Clone)]
    struct Dial(i64);
    impl Dial {
        fn position(&self) -> i64 {
            self.0
        }
        fn turn(&mut self, x: i64) -> bool {
            self.0 = x;
            true
        }
    }

    let dir = tempdir().unwrap();
    let mut store = AdapterStore::open(dir.path(), "dial").unwrap();
    let mut original = adaptive_host!(Dial(0), Dial, read[position], write[turn]).unwrap();
    assert!(original.set("position", 12));
    store.save(1, &original.adapter()).unwrap();
    let mut observer = adaptive_host!(
        original.state().clone(),
        Dial,
        read_only[position],
        previous = store.adapter()
    )
    .unwrap();
    assert_eq!(observer.adaptation().removed, ["position"]);
    assert_eq!(observer.adaptation().probe_calls, 0);
    assert_eq!(observer.adaptation().learning_frames, 0);
    assert!(!observer.set("position", 99));
    assert!(matches!(
        observer.handle(Request::Read {
            name: "position".into()
        }),
        Reply::Value(12)
    ));
    let Reply::Functions(list) = observer.handle(Request::Discover {}) else {
        panic!("discovery failed")
    };
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].signature, Signature::ReadI64);
    store.save(2, &observer.adapter()).unwrap();
    drop(store);
    let reopened = AdapterStore::open(dir.path(), "dial").unwrap();
    assert_eq!(reopened.revision(), Some(2));
    assert_eq!(reopened.adapter(), &observer.adapter());
    let writable = adaptive_host!(
        Dial(0),
        Dial,
        read[position],
        write[turn],
        previous = reopened.adapter()
    )
    .unwrap();
    assert_eq!(writable.adaptation().learning_frames, 3);
    assert_eq!(writable.adaptation().added, ["position"]);
}

#[test]
fn legacy_checkpoint_is_revalidated_and_migrated_without_inheriting_permissions() {
    let dir = tempdir().unwrap();
    start(MIXER, dir.path(), 5).finish();
    let path = dir.path().join("mixer.adapter.json");
    let mut existing: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(existing["format"], 2);
    existing["format"] = json!(1);
    fs::write(&path, serde_json::to_vec(&existing).unwrap()).unwrap();
    assert!(AdapterStore::open(dir.path(), "mixer").is_err());
    for link in existing["links"].as_array_mut().unwrap() {
        assert!(link.as_object_mut().unwrap().remove("schema").is_some());
    }
    fs::write(&path, serde_json::to_vec(&existing).unwrap()).unwrap();
    let mut v6 = start(MIXER, dir.path(), 6);
    let status = v6.status();
    assert_eq!(status["adaptation"]["reused"], json!([]));
    assert_eq!(status["adaptation"]["learning_frames"], 9);
    assert_eq!(status["adaptation"]["removed"], json!(["reverb"]));
    v6.write("reverb", 50, false);
    v6.finish();
    let updated: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(updated["format"], 2);
    assert!(updated["links"][0]["schema"]["reader_signature"].is_string());
    let mut again = start(MIXER, dir.path(), 6);
    assert_eq!(again.status()["adaptation"]["learning_frames"], 0);
    again.finish();
}
