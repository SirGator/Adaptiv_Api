use autoapi::{LocalClient, Reply, Request, Shape};
use serde_json::json;
use std::process::Command;

#[test]
fn nested_inputs_are_strict() {
    let shape:Shape=serde_json::from_value(json!({"object":{"enabled":"bool","name":"text","values":{"list":"number"},"rpm":"integer"}})).unwrap();
    let valid = json!({"enabled":false,"name":"α","values":[1,2.5],"rpm":10});
    assert!(shape.accepts(&valid));
    for (field, bad) in [
        ("enabled", json!(0)),
        ("values", json!([null])),
        ("rpm", json!(1.5)),
        ("name", json!(false)),
        ("extra", json!(0)),
    ] {
        let mut obj = valid.clone();
        obj[field] = bad;
        assert!(!shape.accepts(&obj));
    }
    assert!(!shape.accepts(&json!({})));
}

#[test]
#[ignore = "requires python3"]
fn command_preview_execution_and_host_limits() {
    let mut client =
        LocalClient::spawn(Command::new("python3").args(["examples/robot.py", "simulator"]))
            .unwrap();
    let mut spec = client.commands().unwrap().remove(0);
    let mut args = json!({"label":"Test","points":[{"x":1.5,"y":0}],"reverse":true,"rpm":25});
    let preview = client.preview_command(&spec, &args).unwrap();
    assert_eq!(client.read("motor_rpm").unwrap(), 0);
    assert_eq!(client.execute_command(&spec, &args).unwrap(), preview);
    assert_eq!(client.read("motor_rpm").unwrap(), -25);
    args["rpm"] = json!(61);
    assert!(client.execute_command(&spec, &args).is_err());
    args["rpm"] = json!(5);
    spec.revision += 1;
    assert!(matches!(
        client
            .request(Request::Call {
                command: spec,
                args,
                execute: true
            })
            .unwrap(),
        Reply::Error(_)
    ));
    assert_eq!(client.read("motor_rpm").unwrap(), -25);
    client.finish().unwrap();
}
