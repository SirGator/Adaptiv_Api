use autoapi::{AdaptiveHost, Reader, Writer};
type State = [i64; 2];
const READ: [Reader<State>; 2] = [("a", |s| s[0]), ("b", |s| s[1])];
const WRITE: [Writer<State>; 2] = [
    ("x", |s, x| {
        s[0] = x * 2;
        true
    }),
    ("y", |s, x| {
        s[1] = 100 - x;
        true
    }),
];

#[test]
fn learns_both_orders_and_rejects_fractional_input() {
    for writers in [WRITE, [WRITE[1], WRITE[0]]] {
        let mut host = AdaptiveHost::learn([0, 100], READ, writers).unwrap();
        assert_eq!(host.values(), [0, 100]);
        assert_eq!(host.route("a").unwrap().writer, "x");
        assert_eq!(host.route("b").unwrap().writer, "y");
        assert!(host.set("b", 80));
        assert!(host.set("a", 42));
        assert!(!host.set("a", 43));
        assert!(!host.set("x", 2));
        assert_eq!(host.values(), [42, 80]);
    }
}
#[test]
fn rejects_ambiguous_nonlinear_and_duplicate_effects() {
    let bad: [Writer<State>; 3] = [
        ("z", |s, x| {
            *s = [x, x];
            true
        }),
        ("z", |s, x| {
            s[0] = x * x;
            true
        }),
        ("z", |s, x| {
            s[1] = x;
            true
        }),
    ];
    for writer in bad {
        assert!(AdaptiveHost::learn([0, 0], READ, [writer, WRITE[1]]).is_err());
    }
}
#[test]
fn unexpected_side_effect_does_not_commit() {
    let mut host = AdaptiveHost::learn(
        [0, 0],
        READ,
        [
            ("z", |s, x| {
                s[0] = x;
                if x == 99 {
                    s[1] = 1
                }
                true
            }),
            WRITE[1],
        ],
    )
    .unwrap();
    assert!(!host.set("a", 99));
    assert_eq!(host.values(), [0, 0]);
}
#[test]
fn panel_process() {
    for (value, channel, ok) in [
        ("1700", "rpm", true),
        ("1750", "rpm", false),
        ("42", "brightness", true),
        ("102", "brightness", false),
        ("1", "beta", false),
    ] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_probe"))
            .args([env!("CARGO_BIN_EXE_panel"), value, channel])
            .output()
            .unwrap();
        assert_eq!(out.status.success(), ok);
        if ok {
            assert!(
                String::from_utf8_lossy(&out.stdout).ends_with(&format!("{channel}() = {value}\n"))
            )
        }
    }
}

#[test]
fn reordering_is_not_learning_and_read_write_does_not_change_the_adapter() {
    let source = AdaptiveHost::learn([0, 100], READ, WRITE).unwrap();
    let adapter = source.adapter();
    let mut reordered =
        AdaptiveHost::adapt([6, 90], [READ[1], READ[0]], [WRITE[1], WRITE[0]], &adapter).unwrap();
    let report = reordered.adaptation().clone();
    assert_eq!(report.reused, ["a", "b"]);
    assert_eq!(report.learning_frames, 0);
    assert_eq!(report.probe_calls, 32);
    assert_eq!(reordered.values(), [90, 6]);
    assert!(reordered.set("b", 88));
    assert!(reordered.set("a", 16));
    assert_eq!(reordered.values(), [88, 16]);
    assert_eq!(reordered.adapter(), adapter);
    assert_eq!(reordered.adaptation(), &report);
}

#[test]
fn same_names_cannot_hide_a_changed_effect_or_cross_talk() {
    let original = AdaptiveHost::learn([0, 100], READ, WRITE).unwrap();
    let adapter = original.adapter();
    let mut changed = AdaptiveHost::adapt(
        [0, 100],
        READ,
        [
            ("x", |s, x| {
                s[0] = 3 * x;
                true
            }),
            WRITE[1],
        ],
        &adapter,
    )
    .unwrap();
    assert_eq!(changed.adaptation().retrained, ["a"]);
    assert_eq!(changed.adaptation().reused, ["b"]);
    assert_eq!(changed.adaptation().learning_frames, 3);
    assert!(changed.set("a", 9));
    assert_eq!(changed.values(), [9, 100]);
    // The change occurs after the three training observations.
    let bad = AdaptiveHost::adapt(
        [0, 100],
        READ,
        [
            ("x", |s, x| {
                s[0] = x * 2;
                if x == 5 {
                    s[1] = 0;
                }
                true
            }),
            WRITE[1],
        ],
        &adapter,
    );
    assert!(bad.is_err());
    assert_eq!(original.adapter(), adapter);
    assert_eq!(original.values(), [0, 100]);
}

#[test]
fn stale_and_new_contacts_cannot_claim_the_same_target() {
    let old = AdaptiveHost::learn([0, 100], READ, WRITE)
        .unwrap()
        .adapter();
    let result = AdaptiveHost::adapt([0, 100], READ, [WRITE[0], ("z", WRITE[0].1)], &old);
    assert!(result.is_err());
}

#[test]
fn exposed_reader_must_not_collide_with_generated_writer() {
    assert!(AdaptiveHost::learn([0, 100], [READ[0], ("set_a", READ[1].1)], WRITE).is_err());
}

#[test]
fn a_late_change_or_false_success_cannot_pass_as_a_stable_channel() {
    let source = AdaptiveHost::learn([0, 100], READ, WRITE).unwrap();
    let adapter = source.adapter();
    let changed: [Writer<State>; 3] = [
        ("x", |s, x| {
            s[0] = x * 2;
            if x == 16 {
                s[1] = 0;
            }
            true
        }),
        ("x", |s, x| {
            s[0] = if x < 12 { 2 * x } else { 3 * x };
            true
        }),
        ("x", |s, x| {
            if x != 8 {
                s[0] = x * 2;
            }
            true
        }),
    ];
    for writer in changed {
        assert!(AdaptiveHost::adapt([0, 100], READ, [writer, WRITE[1]], &adapter).is_err());
    }
    assert_eq!(source.adapter(), adapter);
}

#[test]
fn same_scale_with_a_smaller_input_range_is_recognized() {
    let source = AdaptiveHost::learn([0, 100], READ, WRITE).unwrap();
    let mut next = AdaptiveHost::adapt(
        [0, 100],
        READ,
        [
            ("x", |s, x| {
                if x > 12 {
                    return false;
                }
                s[0] = x * 2;
                true
            }),
            WRITE[1],
        ],
        &source.adapter(),
    )
    .unwrap();
    assert_eq!(next.adaptation().retrained, ["a"]);
    assert_eq!(next.adaptation().reused, ["b"]);
    assert!(next.set("a", 24));
    assert!(!next.set("a", 26));
    assert_eq!(next.values(), [24, 100]);
}

#[test]
fn read_only_channels_must_survive_probes_and_runtime_writes() {
    use autoapi::{Adapter, Reply, Request};
    let prior = AdaptiveHost::learn([0, 100], READ, WRITE)
        .unwrap()
        .adapter();
    let mut host = AdaptiveHost::adapt_with_read_only(
        [0, 100],
        [READ[0]],
        [("x", |s, x| {
            s[0] = x * 2;
            if x == 21 {
                s[1] = 0;
            }
            true
        })],
        &[READ[1]],
        &prior,
    )
    .unwrap();
    assert_eq!(host.adaptation().learning_frames, 0);
    assert!(host.route("b").is_none());
    assert!(!host.set("b", 50));
    assert!(!host.set("a", 42));
    assert_eq!(host.state(), &[0, 100]);
    assert!(host.set("a", 40));
    assert!(matches!(
        host.handle(Request::Read { name: "b".into() }),
        Reply::Value(100)
    ));
    let invalid = AdaptiveHost::adapt_with_read_only(
        [0, 100],
        [READ[0]],
        [("x", |s, x| {
            s[0] = x * 2;
            s[1] = x;
            true
        })],
        &[READ[1]],
        &Adapter::default(),
    );
    assert!(invalid.is_err());
}
