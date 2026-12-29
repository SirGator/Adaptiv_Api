mod support;
use serde_json::{Value, json};
use std::process::Command;
use support::{GREENHOUSE, MIXER, Session};

fn discover(host: &mut Session) -> Value {
    host.call(json!({"op": "discover"}))["functions"].take()
}

fn exercise(program: &str, key: &str, old: i64, fine: i64, added: &str, new_value: i64) {
    let mut host = Session::start(&mut Command::new(program));
    let v1 = discover(&mut host);
    assert_eq!(v1.as_array().unwrap().len(), 4);
    host.write(key, old, true);
    host.write(key, fine, false);
    assert!(host.read(added)["error"].is_string());

    host.update(2);
    let v2 = discover(&mut host);
    assert_eq!(v2.as_array().unwrap().len(), 6);
    assert_eq!(host.read(key)["value"], old);
    host.write(key, old, true);
    host.write(key, fine, true);
    host.write(added, new_value, true);

    let active = host.status();
    for invalid in [
        json!({"update":3}),
        json!({"update":99}),
        json!({"update":1,"op":"status"}),
    ] {
        assert!(host.call(invalid)["error"].is_string());
        assert_eq!(host.status(), active);
        assert_eq!(discover(&mut host), v2);
        assert_eq!(host.read(key)["value"], fine);
        assert_eq!(host.read(added)["value"], new_value);
    }
    host.write(key, old, true);
    host.update(1);
    assert_eq!(discover(&mut host), v1);
    assert!(host.read(added)["error"].is_string());
    host.write(added, new_value, false);
    assert_eq!(host.read(key)["value"], old);
    host.finish();
}

#[test]
fn mixer_update() {
    exercise(MIXER, "volume", 42, 43, "bass", 5)
}

#[test]
fn greenhouse_update() {
    exercise(GREENHOUSE, "humidity", 60, 63, "vent", 70)
}

#[test]
fn selective_changes_additions_and_removals() {
    for (program, stable, changed, added, target) in [
        (MIXER, ["balance", "volume"], "bass", "reverb", -7),
        (GREENHOUSE, ["humidity", "temperature"], "vent", "shade", 72),
    ] {
        let mut host = Session::start(&mut Command::new(program));
        host.update(2);
        assert_eq!(host.status()["adaptation"]["learning_frames"], 9);
        if program == GREENHOUSE {
            host.write(changed, target, false);
        }
        host.write(stable[0], 24, true);
        host.update(4);
        let status = host.status();
        println!("{program} 2 → 4   {status}");
        assert_eq!(status["adaptation"]["reused"], json!(stable));
        assert_eq!(status["adaptation"]["retrained"], json!([changed]));
        assert_eq!(status["adaptation"]["learning_frames"], 3);
        assert_eq!(host.read(stable[0])["value"], 24);
        host.write(changed, target, true);
        host.update(4);
        assert_eq!(host.status(), status);
        host.update(5);
        let status = host.status();
        println!("{program} 4 → 5   {status}");
        assert_eq!(status["adaptation"]["added"], json!([added]));
        assert_eq!(status["adaptation"]["reused"].as_array().unwrap().len(), 3);
        assert_eq!(status["adaptation"]["learning_frames"], 3);
        assert_eq!(host.read(changed)["value"], target);
        host.write(added, 70, true);
        assert_eq!(host.read(added)["value"], 70);
        host.update(4);
        let status = host.status();
        println!("{program} 5 → 4   {status}");
        assert_eq!(status["adaptation"]["removed"], json!([added]));
        assert_eq!(status["adaptation"]["learning_frames"], 0);
        host.write(added, 20, false);
        assert!(host.read(added)["error"].is_string());
        host.update(5);
        assert_eq!(host.read(added)["value"], 70);
        assert_eq!(host.status()["adaptation"]["added"], json!([added]));
        host.finish();
    }
}

#[test]
fn all_50_version_pairs_preserve_values_and_revoke_removed_channels() {
    // Independent expectations in public channel order, unrelated to the
    // order in which the different program versions register the methods.
    let versions = [(1, 2), (2, 3), (4, 3), (5, 4), (6, 3)];
    for (app, names) in [
        (MIXER, ["volume", "balance", "bass", "reverb"]),
        (GREENHOUSE, ["humidity", "temperature", "vent", "shade"]),
    ] {
        for (from, old_len) in versions {
            for (to, new_len) in versions {
                let mut host =
                    Session::start(Command::new(app).arg("--revision").arg(from.to_string()));
                let original = host.status();
                for name in &names[..old_len] {
                    host.write(name, 10, true);
                }
                host.update(to);
                let current = host.status();
                assert_eq!(current["version"], to);
                if from == to {
                    assert_eq!(current, original);
                } else {
                    let retained = match from.min(to) {
                        1 => 0,
                        2 => 2,
                        _ => 3,
                    };
                    let report = &current["adaptation"];
                    let common = old_len.min(new_len);
                    for (category, expected) in [
                        ("reused", &names[..retained]),
                        ("retrained", &names[retained..common]),
                        ("added", &names[common..new_len]),
                        ("removed", &names[common..old_len]),
                    ] {
                        let mut expected = expected.to_vec();
                        expected.sort();
                        assert_eq!(
                            report[category],
                            json!(expected),
                            "{app} {from} -> {to} {category}"
                        );
                    }
                    assert_eq!(report["learning_frames"], 3 * (new_len - retained));
                }
                let list = discover(&mut host);
                let read_only = if to == 6 { &names[3..] } else { &names[0..0] };
                assert_eq!(current["adaptation"]["read_only"], json!(read_only));
                assert_eq!(
                    list.as_array().unwrap().len(),
                    new_len * 2 + read_only.len()
                );
                for (i, name) in names.iter().enumerate() {
                    if i < new_len {
                        let expected = if i < old_len { 10 } else { 0 };
                        assert_eq!(host.read(name)["value"], expected);
                        host.write(name, i64::MAX, false);
                        host.write(name, i64::MIN, false);
                        assert_eq!(host.read(name)["value"], expected);
                    } else if read_only.contains(name) {
                        let expected = if i < old_len { 10 } else { 0 };
                        assert_eq!(host.read(name)["value"], expected);
                        assert!(
                            !list
                                .as_array()
                                .unwrap()
                                .iter()
                                .any(|f| f["name"] == format!("set_{name}"))
                        );
                        host.write(name, 70, false);
                        assert_eq!(host.read(name)["value"], expected);
                    } else {
                        assert!(host.read(name)["error"].is_string());
                        host.write(name, 10, false);
                    }
                }
                assert_eq!(host.status(), current);
                host.finish();
            }
        }
    }
}

// An independent oracle for representable public values. It never supplies
// a mapping to the host or client.
fn accepts(name: &str, version: u8, value: i64) -> bool {
    let percent = (0..=100).contains(&value);
    match name {
        "volume" => percent && (version != 1 || value % 2 == 0),
        "balance" => (-50..=50).contains(&value),
        "bass" => version >= 2 && (-12..=12).contains(&value),
        "humidity" => percent && (version != 1 || value % 5 == 0),
        "temperature" => (10..=40).contains(&value),
        "vent" => version >= 2 && percent && value % (if version == 2 { 10 } else { 2 }) == 0,
        "shade" | "reverb" => version == 5 && percent,
        _ => panic!("missing test contract"),
    }
}

#[test]
fn repeated_upgrades_keep_values_and_limits_stable() {
    // Every channel sees every integer from -60 to 120 on every working
    // version. Different phases prevent a swap of two channels going unnoticed.
    for (app, names, mut state) in [
        (MIXER, ["volume", "balance", "bass", "reverb"], [0, 0, 0, 0]),
        (
            GREENHOUSE,
            ["humidity", "temperature", "vent", "shade"],
            [50, 20, 0, 0],
        ),
    ] {
        let mut host = Session::start(&mut Command::new(app));
        for step in 0..181 {
            for (version, visible) in [(1, 2), (2, 3), (4, 3), (5, 4), (6, 4)] {
                host.update(version);
                if version == 2 {
                    assert!(host.call(json!({"update":3}))["error"].is_string());
                    assert_eq!(host.status()["version"], 2);
                }
                for (i, name) in names.iter().enumerate() {
                    let value = (step + i as i64 * 31) % 181 - 60;
                    let valid = accepts(name, version, value);
                    host.write(name, value, valid);
                    if valid {
                        state[i] = value;
                    }
                }
                for (i, name) in names.iter().enumerate() {
                    let reply = host.read(name);
                    if i < visible {
                        assert_eq!(
                            reply["value"], state[i],
                            "{app} V{version} {name} step {step}"
                        );
                    } else {
                        assert!(reply["error"].is_string());
                    }
                }
            }
        }
        host.finish();
    }
}
