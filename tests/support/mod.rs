use autoapi::LocalClient;
use serde_json::{Value, json};
use std::process::Command;

pub const MIXER: &str = env!("CARGO_BIN_EXE_mixer");
pub const GREENHOUSE: &str = env!("CARGO_BIN_EXE_greenhouse");

/// Keep one host process alive for the entire sequence, including updates.
pub struct Session(LocalClient);

impl Session {
    pub fn start(cmd: &mut Command) -> Self {
        Self(LocalClient::spawn(cmd).unwrap())
    }

    pub fn call(&mut self, req: Value) -> Value {
        self.0.exchange(&req).unwrap()
    }

    pub fn status(&mut self) -> Value {
        self.call(json!({"op":"status"}))
    }

    pub fn update(&mut self, version: u8) {
        assert_eq!(
            self.call(json!({"update":version})),
            json!({"accepted":true})
        );
    }

    pub fn read(&mut self, name: &str) -> Value {
        self.call(json!({"op":"read","name":name}))
    }

    pub fn write(&mut self, name: &str, value: i64, accepted: bool) {
        let result = self.call(json!({"op":"write","name":format!("set_{name}"),"value":value}));
        assert_eq!(result, json!({"accepted":accepted}), "set_{name}({value})");
    }

    pub fn finish(self) {
        self.0.finish().unwrap();
    }
}
