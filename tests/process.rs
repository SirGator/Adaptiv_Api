use autoapi::{Handler, Host, Reply};
use std::process::Command;

const LAMP: &str = env!("CARGO_BIN_EXE_lamp");
const COUNTER: &str = env!("CARGO_BIN_EXE_counter");
fn probe() -> Command {
    Command::new(env!("CARGO_BIN_EXE_probe"))
}

#[test]
fn same_client_two_hosts() {
    for (host, expected) in [
        (LAMP, "brightness() = 15\ndim(42)\nbrightness() = 42\n"),
        (
            COUNTER,
            "current_count() = 0\nreset_to(42)\ncurrent_count() = 42\n",
        ),
    ] {
        let result = probe().args([host, "42"]).output().unwrap();
        assert!(result.status.success());
        assert_eq!(String::from_utf8(result.stdout).unwrap(), expected);
    }
}

#[test]
fn read_only_and_limits() {
    let result = probe().arg(LAMP).output().unwrap();
    assert!(result.status.success());
    assert_eq!(result.stdout, b"brightness() = 15\n");
    let result = probe().args([LAMP, "101"]).output().unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("write rejected"));
}

#[test]
fn invalid_requests_never_dispatch() {
    let host = Host::new(vec![
        ("read", Handler::Read(|| 7)),
        ("write", Handler::Write(|_| panic!())),
    ])
    .unwrap();
    let requests = br#"{"op":"write","name":"read","value":2}
{"op":"read","name":"write"}
{"op":"write","name":"private","value":2}
{"op":"write","name":"write","value":1.5}
{"op":"write","name":"write","value":1,"extra":true}
{"op":"read","name":"read"}
"#;
    let mut output = Vec::new();
    host.serve(requests.as_slice(), &mut output).unwrap();
    let replies: Vec<Reply> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(replies.len(), 6);
    assert!(replies[..5].iter().all(|r| matches!(r, Reply::Error(_))));
    assert!(matches!(replies[5], Reply::Value(7)));
}

#[test]
fn probe_can_select_host_revisions_without_its_own_route_table() {
    let program = env!("CARGO_BIN_EXE_greenhouse");
    let list = probe()
        .args([program, "--", "--revision", "5"])
        .output()
        .unwrap();
    assert!(list.status.success());
    assert!(
        String::from_utf8(list.stdout)
            .unwrap()
            .contains("shade() = 0")
    );
    for (v, works) in [("2", false), ("4", true)] {
        let out = probe()
            .args([program, "72", "vent", "--", "--revision", v])
            .output()
            .unwrap();
        assert_eq!(out.status.success(), works);
        if works {
            assert!(
                String::from_utf8(out.stdout)
                    .unwrap()
                    .ends_with("vent() = 72\n")
            );
        }
    }
}
