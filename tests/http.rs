#![cfg(feature = "http")]
use autoapi::{LocalClient, Reply, Request};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(port: &str) -> (Server, String) {
    let mut server = Server(
        Command::new("python3")
            .args(["examples/robot.py", "simulator", "--http", port])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut url = String::new();
    BufReader::new(server.0.stdout.take().unwrap())
        .read_line(&mut url)
        .unwrap();
    assert!(url.starts_with("http://127.0.0.1:"));
    (server, url.trim().to_owned())
}

fn adapter(url: &str, delivery: bool) -> LocalClient {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_autoapi-http"));
    if delivery {
        cmd.arg("--allow-delivery");
    }
    LocalClient::spawn(cmd.arg(url)).unwrap()
}

#[test]
#[ignore = "requires Python 3 and loopback sockets"]
fn delivery_requires_opt_in_and_matching_server_instance() {
    let (server, url) = start("0");
    let mut observer = adapter(&url, false);
    let channel = observer.describe().unwrap().remove(0);
    let send = |client: &mut LocalClient| {
        client
            .request(Request::Deliver {
                channel: channel.clone(),
                value: 30,
            })
            .unwrap()
    };
    assert!(matches!(send(&mut observer), Reply::Error(_)));
    assert_eq!(observer.read("motor_rpm").unwrap(), 0);
    let mut sender = adapter(&url, true);
    sender.describe().unwrap();
    assert!(matches!(send(&mut sender), Reply::Effect { after: 30, .. }));
    assert_eq!(observer.read("motor_rpm").unwrap(), 30);
    let args =
        serde_json::json!({"label":"demo","reverse":false,"points":[{"x":1,"y":2}],"rpm":15});
    let mut caller = adapter(&url, false);
    let spec = caller.commands().unwrap().remove(0);
    caller.preview_command(&spec, &args).unwrap();
    assert!(caller.execute_command(&spec, &args).is_err());
    assert_eq!(observer.read("motor_rpm").unwrap(), 30);
    sender.execute_command(&spec, &args).unwrap();
    assert_eq!(observer.read("motor_rpm").unwrap(), 15);
    let mut planner =
        LocalClient::spawn(Command::new("python3").arg("examples/planner.py")).unwrap();
    let mut previewer = adapter(&url, false);
    let params = serde_json::json!({"rpm":25,"reverse":false});
    let preview =
        autoapi::preview_structured(&mut planner, &mut previewer, params.as_object().unwrap())
            .unwrap();
    assert_eq!(
        preview.observations[0]["points"][0],
        serde_json::json!({"x":1.5,"y":0.25})
    );
    assert_eq!(observer.read("motor_rpm").unwrap(), 15);
    drop(server);
    let port = reqwest::Url::parse(&url).unwrap().port().unwrap();
    let (_server, new_url) = start(&port.to_string());
    assert_eq!(url, new_url);
    assert!(matches!(send(&mut sender), Reply::Error(_)));
    assert!(sender.describe().is_err());
    let mut fresh = adapter(&url, false);
    fresh.describe().unwrap();
    assert_eq!(fresh.read("motor_rpm").unwrap(), 0);
}

#[test]
fn rejects_remote_plaintext_before_connecting() {
    let status = Command::new(env!("CARGO_BIN_EXE_autoapi-http"))
        .arg("http://example.invalid/autoapi")
        .stdin(Stdio::null())
        .status()
        .unwrap();
    assert!(!status.success());
}
