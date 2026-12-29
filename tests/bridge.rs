use autoapi::{
    Basis, Bridge, Channel, LocalClient, Meaning, Quantity, Refusal, Reply, Request, Unit,
};
use serde_json::json;
use std::process::Command;

fn sensor() -> LocalClient {
    LocalClient::spawn(&mut Command::new(env!("CARGO_BIN_EXE_sensor"))).unwrap()
}
fn greenhouse() -> LocalClient {
    LocalClient::spawn(&mut Command::new(env!("CARGO_BIN_EXE_greenhouse"))).unwrap()
}
fn advance(client: &mut LocalClient) {
    let reply: Reply = client.exchange(&json!({"op":"advance"})).unwrap();
    assert!(matches!(reply, Reply::Accepted(true)));
}
fn confirm(source: &mut LocalClient, target: &mut LocalClient) -> Bridge {
    let mut bridge = Bridge::discover(source, target).unwrap();
    assert!(!bridge.ready());
    for step in 0..6 {
        if step != 0 {
            advance(source)
        }
        let done = bridge.observe(source, target).unwrap();
        assert_eq!(done, step == 5);
    }
    assert!(bridge.ready());
    bridge
}

#[test]
fn discovery_and_trials_cannot_modify_the_target() {
    let mut s = sensor();
    let mut t = greenhouse();
    let mut plan = Bridge::discover(&mut s, &mut t).unwrap();
    assert_eq!(plan.proposals().len(), 2);
    assert_eq!(
        plan.refused(),
        [
            ("brightness_percent".into(), Refusal::MissingTarget),
            ("sample_number".into(), Refusal::UnknownMeaningOrUnit)
        ]
    );
    for _ in 0..8 {
        assert!(!plan.observe(&mut s, &mut t).unwrap());
    }
    assert!(plan.proposals().iter().all(|p| p.confirmations() == 1));
    assert!(
        plan.transfer(&mut s, &mut t, "relative_humidity_percent")
            .is_err()
    );
    let mut plan = confirm(&mut s, &mut t);
    assert_eq!(t.read("temperature").unwrap(), 20);
    assert_eq!(t.read("humidity").unwrap(), 50);
    assert!(plan.transfer(&mut s, &mut t, "brightness_percent").is_err());
    assert_eq!(
        plan.transfer(&mut s, &mut t, "read_temperature_fahrenheit")
            .unwrap(),
        35
    );
    assert_eq!(t.read("temperature").unwrap(), 35);
    assert_eq!(t.read("humidity").unwrap(), 50);
    assert_eq!(
        plan.transfer(&mut s, &mut t, "relative_humidity_percent")
            .unwrap(),
        60
    );
    assert_eq!(t.read("humidity").unwrap(), 60);
    advance(&mut s);
    assert_eq!(
        plan.transfer(&mut s, &mut t, "read_temperature_fahrenheit")
            .unwrap(),
        40
    );
    assert!(plan.proposals().iter().all(|p| p.confirmations() == 5));
    s.finish().unwrap();
    t.finish().unwrap();
}

#[test]
fn same_percent_values_do_not_link_to_sound_volume() {
    let mut s = sensor();
    let mut t = LocalClient::spawn(&mut Command::new(env!("CARGO_BIN_EXE_mixer"))).unwrap();
    let mut plan = Bridge::discover(&mut s, &mut t).unwrap();
    assert!(plan.proposals().is_empty());
    assert!(!plan.observe(&mut s, &mut t).unwrap());
    assert!(plan.transfer(&mut s, &mut t, "brightness_percent").is_err());
    assert_eq!(t.read("volume").unwrap(), 0);
    t.finish().unwrap();
    s.finish().unwrap();
}

#[test]
fn version_change_invalidates_evidence_and_stale_delivery() {
    let mut s = sensor();
    let mut t = greenhouse();
    let mut plan = confirm(&mut s, &mut t);
    let channel = plan.proposals()[0].target.clone();
    let reply: Reply = t.exchange(&json!({"update":2})).unwrap();
    assert!(matches!(reply, Reply::Accepted(true)));
    assert!(matches!(
        t.request(Request::Deliver { channel, value: 35 }).unwrap(),
        Reply::Error(_)
    ));
    assert!(
        plan.transfer(&mut s, &mut t, "read_temperature_fahrenheit")
            .is_err()
    );
    assert!(!plan.ready());
    assert_eq!(t.read("temperature").unwrap(), 20);
    assert!(plan.proposals().iter().all(|p| p.confirmations() == 0));
    assert!(!plan.observe(&mut s, &mut t).unwrap());
    assert!(plan.proposals().iter().all(|p| p.confirmations() == 1));
    s.finish().unwrap();
    t.finish().unwrap();
}

#[test]
fn identical_contract_in_another_process_does_not_inherit_approval() {
    let mut s = sensor();
    let mut t = greenhouse();
    let mut plan = confirm(&mut s, &mut t);
    t.finish().unwrap();
    let mut t = greenhouse();
    assert!(
        plan.transfer(&mut s, &mut t, "read_temperature_fahrenheit")
            .is_err()
    );
    assert!(!plan.ready());
    assert_eq!(t.read("temperature").unwrap(), 20);
    t.finish().unwrap();
    s.finish().unwrap();
}

fn temp(name: &str, writable: bool) -> Channel {
    Channel {
        name: name.into(),
        native_type: "i16".into(),
        revision: None,
        writable,
        meaning: Meaning {
            quantity: Some(Quantity::Temperature),
            unit: Some(Unit::Celsius),
            basis: Basis::Name,
        },
    }
}

#[test]
fn rejects_ambiguity_missing_units_and_read_only_targets() {
    let source = temp("temp_celsius", false);
    let target = temp("temperature_celsius", true);
    for (targets, reason) in [
        (
            vec![target.clone(), temp("get_temperature_celsius", true)],
            Refusal::Ambiguous,
        ),
        (vec![temp("cold", false)], Refusal::ReadOnly),
        (
            vec![Channel {
                meaning: Meaning {
                    unit: None,
                    ..target.meaning
                },
                ..target.clone()
            }],
            Refusal::UnknownMeaningOrUnit,
        ),
    ] {
        let plan = Bridge::plan(vec![source.clone()], targets).unwrap();
        assert!(plan.proposals().is_empty());
        assert_eq!(plan.refused()[0].1, reason);
    }
    let ambiguous = Bridge::plan(
        vec![source.clone(), temp("second", false)],
        vec![target.clone()],
    )
    .unwrap();
    assert!(ambiguous.proposals().is_empty());
    assert!(Bridge::plan(vec![source.clone(), source], vec![target]).is_err());
}

#[test]
fn unit_conversion_is_exact_and_checked() {
    use Unit::*;
    for (x, a, y, b) in [
        (-40, Fahrenheit, -40, Celsius),
        (95, Fahrenheit, 35, Celsius),
        (5, Percent, 50, Permille),
        (100, Kilopascal, 100000, Pascal),
    ] {
        assert_eq!(a.convert(x, b), Some(y));
        assert_eq!(b.convert(y, a), Some(x));
    }
    assert_eq!(Fahrenheit.convert(70, Celsius), None);
    assert_eq!(Celsius.convert(i64::MAX, Fahrenheit), None);
    assert_eq!(Percent.convert(40, Rpm), None);
    assert_eq!(Permille.convert(123, Percent), None);
}

#[test]
fn the_same_command_line_client_runs_both_demonstrations() {
    for (target, count) in [("mixer", 0), ("greenhouse", 2)] {
        let result = Command::new(env!("CARGO_BIN_EXE_connect"))
            .arg(target)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(
            String::from_utf8_lossy(&result.stdout).contains(&format!("{count} Übertragungen"))
        );
    }
}

fn renew(bridge: &mut Bridge, source: &mut LocalClient, target: &mut LocalClient) {
    for _ in 0..7 {
        if bridge.observe(source, target).unwrap() {
            return;
        }
        advance(source);
    }
    panic!("coupling was not confirmed");
}

#[test]
fn the_same_bridge_recovers_from_two_api_updates_and_quarantines_only_ambiguous_quantities() {
    let (mut s, mut t) = (sensor(), greenhouse());
    let mut bridge = confirm(&mut s, &mut t);
    let next = |client: &mut LocalClient, revision| {
        let reply: Reply = client.exchange(&json!({"update":revision})).unwrap();
        assert!(matches!(reply, Reply::Accepted(true)));
    };
    next(&mut s, 2);
    assert!(
        bridge
            .transfer(&mut s, &mut t, "read_temperature_fahrenheit")
            .is_err()
    );
    assert!(!bridge.ready());
    assert!(s.read("read_temperature_fahrenheit").is_err());
    assert!(bridge.proposals().iter().all(|p| p.confirmations() == 0));
    next(&mut t, 2);
    renew(&mut bridge, &mut s, &mut t);
    assert_eq!(bridge.proposals().len(), 2);
    assert_eq!(t.read("temperature").unwrap(), 20);
    assert_eq!(t.read("humidity").unwrap(), 50);
    let expected = s.read("get_temperature_celsius").unwrap();
    let humidity = s.read("humidity_permille").unwrap();
    assert_eq!(
        bridge
            .transfer(&mut s, &mut t, "get_temperature_celsius")
            .unwrap(),
        expected
    );
    assert_eq!(
        bridge
            .transfer(&mut s, &mut t, "humidity_permille")
            .unwrap()
            * 10,
        humidity
    );
    next(&mut s, 3);
    renew(&mut bridge, &mut s, &mut t);
    assert_eq!(bridge.proposals().len(), 1);
    assert_eq!(
        bridge
            .refused()
            .iter()
            .filter(|(_, r)| *r == Refusal::Ambiguous)
            .count(),
        2
    );
    assert!(
        bridge
            .transfer(&mut s, &mut t, "get_temperature_celsius")
            .is_err()
    );
    assert!(
        bridge
            .transfer(&mut s, &mut t, "read_temperature_fahrenheit")
            .is_err()
    );
    bridge
        .transfer(&mut s, &mut t, "humidity_permille")
        .unwrap();
    assert_eq!(t.read("temperature").unwrap(), expected);
    let before = s.describe().unwrap();
    let reply: Reply = s.exchange(&json!({"update":99})).unwrap();
    assert!(matches!(reply, Reply::Error(_)));
    assert_eq!(s.describe().unwrap(), before);
    next(&mut s, 1);
    next(&mut t, 1);
    renew(&mut bridge, &mut s, &mut t);
    assert_eq!(bridge.proposals().len(), 2);
    assert!(
        bridge
            .transfer(&mut s, &mut t, "read_temperature_fahrenheit")
            .is_ok()
    );
    s.finish().unwrap();
    t.finish().unwrap();
}

#[test]
fn update_demo_finishes_with_correct_transfers_and_warnings() {
    let output = Command::new(env!("CARGO_BIN_EXE_connect"))
        .args(["greenhouse", "--updates"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let out = String::from_utf8(output.stdout).unwrap();
    assert!(out.contains("read_temperature_fahrenheit (95) → temperature (35)"));
    assert!(out.contains("humidity_permille (500) → humidity (50)"));
    assert_eq!(out.matches("(mehrdeutig)").count(), 2);
    assert_eq!(out.matches("2 Übertragungen").count(), 2);
    assert_eq!(out.matches("1 Übertragung an greenhouse").count(), 1);
}

#[cfg(unix)]
#[test]
fn acknowledged_but_unapplied_write_revokes_approval() {
    let description =
        serde_json::to_string(&Reply::Channels(vec![temp("temperature", true)])).unwrap();
    let mut target = LocalClient::spawn(Command::new("sh").env("DESCRIPTION", description).args([
        "-c",
        r#"
        while IFS= read -r request; do
            case "$request" in
                *'"op":"describe"'*) echo "$DESCRIPTION" ;;
                *'"op":"read"'*) echo '{"value":20}' ;;
                *)
                    value=${request##*'"value":'}
                    printf '{"effect":{"name":"temperature","before":20,"after":%s}\n' "$value"
                    ;;
            esac
        done
    "#,
    ]))
    .unwrap();
    let mut source = sensor();
    let mut bridge = confirm(&mut source, &mut target);
    let name = "read_temperature_fahrenheit";
    let error = bridge.transfer(&mut source, &mut target, name).unwrap_err();
    assert_eq!(error.to_string(), "readback mismatch");
    assert!(!bridge.ready());
    assert_eq!(bridge.proposals()[0].confirmations(), 0);
    assert!(bridge.transfer(&mut source, &mut target, name).is_err());
    source.finish().unwrap();
    target.finish().unwrap();
}

#[test]
fn declared_native_width_and_signedness_limit_transfer_values() {
    for (ty, min, max) in [
        ("i8", i64::from(i8::MIN), i64::from(i8::MAX)),
        ("i16", i64::from(i16::MIN), i64::from(i16::MAX)),
        ("i32", i64::from(i32::MIN), i64::from(i32::MAX)),
        ("i64", i64::MIN, i64::MAX),
        ("u8", 0, i64::from(u8::MAX)),
        ("u16", 0, i64::from(u16::MAX)),
        ("u32", 0, i64::from(u32::MAX)),
    ] {
        let c = Channel {
            native_type: ty.into(),
            ..temp("sensor", false)
        };
        assert!(c.represents(min) && c.represents(max));
        if let Some(invalid) = min.checked_sub(1) {
            assert!(!c.represents(invalid));
        }
        if let Some(invalid) = max.checked_add(1) {
            assert!(!c.represents(invalid));
        }
    }
    let unknown = Channel {
        native_type: "String".into(),
        ..temp("sensor", false)
    };
    assert!(!unknown.represents(0));
    assert!(Bridge::plan(vec![unknown], vec![temp("target", true)]).is_err());
}

#[cfg(unix)]
#[test]
fn invalid_source_value_never_reaches_a_target_preview() {
    let source_desc = Channel {
        native_type: "u8".into(),
        ..temp("source", false)
    };
    let desc = serde_json::to_string(&Reply::Channels(vec![source_desc])).unwrap();
    let mut source = LocalClient::spawn(Command::new("sh").env("DESCRIPTION", desc).args([
        "-c",
        r#"
        while IFS= read -r request; do
            case "$request" in
                *'"op":"describe"'*) echo "$DESCRIPTION" ;;
                *'"op":"read"'*) echo '{"value":-1}' ;;
                *) exit 1 ;;
            esac
        done
    "#,
    ]))
    .unwrap();
    let mut target = greenhouse();
    let mut bridge = Bridge::discover(&mut source, &mut target).unwrap();
    assert_eq!(
        bridge
            .observe(&mut source, &mut target)
            .unwrap_err()
            .to_string(),
        "reading outside declared source type"
    );
    assert_eq!(bridge.proposals()[0].confirmations(), 0);
    assert_eq!(target.read("temperature").unwrap(), 20);
    source.finish().unwrap();
    target.finish().unwrap();
}
