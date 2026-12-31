use autoapi::{LocalClient, preview_structured};
use serde_json::{Map, Value, json};
use std::process::Command;

fn planner() -> LocalClient {
    LocalClient::spawn(Command::new("python3").arg("examples/planner.py")).unwrap()
}

fn robot() -> LocalClient {
    LocalClient::spawn(Command::new("python3").args(["examples/robot.py", "simulator"])).unwrap()
}

fn parameters() -> Map<String, Value> {
    json!({"rpm": 25, "reverse": false})
        .as_object()
        .unwrap()
        .clone()
}

#[test]
#[ignore = "requires python3"]
fn route_fields_are_mapped_converted_and_verified_through_the_cli() {
    let output = Command::new(env!("CARGO_BIN_EXE_autoapi-structured-link"))
        .args([
            "--params",
            r#"{"rpm":25,"reverse":false}"#,
            "python3",
            "examples/planner.py",
            "--",
            "python3",
            "examples/robot.py",
            "simulator",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let mut lines = stdout.lines();
    assert!(
        lines
            .next()
            .unwrap()
            .starts_with("planned_route → preview_route")
    );
    let reports: Vec<Value> = lines
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(reports.len(), 3);
    assert_eq!(
        reports[0],
        json!({"label":"Halle A / Route 1","points":[{"x":1.5,"y":0.25},{"x":3.0,"y":2.0}],"rpm":25,"reverse":false})
    );
    assert_eq!(reports[2]["points"][0], json!({"x":0.125,"y":-0.375}));
}

#[test]
#[ignore = "requires python3"]
fn required_parameters_are_explicit_and_previews_leave_state_unchanged() {
    let (mut source, mut target) = (planner(), robot());
    assert_eq!(
        preview_structured(&mut source, &mut target, &Map::new())
            .unwrap_err()
            .to_string(),
        "missing field reverse"
    );
    let result = preview_structured(&mut source, &mut target, &parameters()).unwrap();
    assert_eq!(target.read("motor_rpm").unwrap(), 0);
    let command = target
        .commands()
        .unwrap()
        .into_iter()
        .find(|cmd| cmd.name == result.command)
        .unwrap();
    assert!(
        target
            .execute_command(&command, &result.observations[0])
            .is_err()
    );
    assert_eq!(target.read("motor_rpm").unwrap(), 0);
}

#[test]
#[ignore = "requires python3"]
fn incompatible_frames_ambiguous_pairs_changes_and_swapped_axes_are_rejected() {
    for (mode, expected) in [
        ("frame", "coordinate frame mismatch"),
        ("ambiguity", "ambiguous structured source or command"),
        ("swap", "target interpreted different arguments"),
        ("revision", "structured catalog changed during preview"),
    ] {
        let mut source = planner();
        let mut target = LocalClient::spawn(Command::new("python3").args([
            "-c",
            r#"
import json, runpy, sys
robot = runpy.run_path("examples/robot.py")
handle = robot["handle"]
mode = sys.argv[2]
state = num_descriptions = 0
for line in sys.stdin:
    reply, state = handle(json.loads(line), state)
    if "structured" in reply:
        num_descriptions += 1
        targets = reply["structured"]["targets"]
        if mode == "ambiguity":
            other = {**targets[0], "command": {**targets[0]["command"], "name": "other"}}
            targets.append(other)
        if mode == "frame":
            targets[0]["input"]["object"]["points"]["type"]["list"]["object"]["x"]["type"]["length"]["frame"] = "elsewhere"
        if mode == "revision" and num_descriptions > 1:
            targets[0]["command"]["revision"] += 1
    if mode == "swap" and "result" in reply:
        for point in reply["result"]["value"]["points"]:
            point["x"], point["y"] = point["y"], point["x"]
    print(json.dumps(reply), flush=True)
"#,
            "simulator",
            mode,
        ])).unwrap();
        let error = preview_structured(&mut source, &mut target, &parameters()).unwrap_err();
        assert!(error.to_string().contains(expected), "{mode}: {error}");
        assert_eq!(target.read("motor_rpm").unwrap(), 0);
    }
}
