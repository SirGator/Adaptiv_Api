pub(crate) const MAX_REQUEST: usize = 4096;
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, Write};

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Signature {
    ReadI64,
    WriteI64,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct Function {
    pub name: String,
    pub signature: Signature,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    DescribeStructured {},
    ReadStructured {
        name: String,
        revision: u32,
    },
    Commands {},
    Call {
        command: crate::CommandSpec,
        args: serde_json::Value,
        execute: bool,
    },
    Discover {},
    Describe {},
    Preview {
        channel: crate::Channel,
        value: i64,
    },
    Deliver {
        channel: crate::Channel,
        value: i64,
    },
    Read {
        name: String,
    },
    Write {
        name: String,
        value: i64,
    },
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    Structured(crate::StructuredCatalog),
    StructuredValue(serde_json::Value),
    Commands(Vec<crate::CommandSpec>),
    Result {
        executed: bool,
        value: serde_json::Value,
    },
    Functions(Vec<Function>),
    Channels(Vec<crate::Channel>),
    Effect {
        name: String,
        before: i64,
        after: i64,
    },
    Value(i64),
    Accepted(bool),
    Error(String),
}

pub enum Handler {
    Read(fn() -> i64),
    Write(fn(i64) -> bool),
}

pub struct Host(Vec<(&'static str, Handler)>);
impl Host {
    pub fn new(entries: Vec<(&'static str, Handler)>) -> io::Result<Self> {
        let mut names = std::collections::BTreeSet::new();
        for (name, _) in &entries {
            if name.is_empty() || !names.insert(name) {
                return Err(io::Error::other("invalid or duplicate function"));
            }
        }
        Ok(Self(entries))
    }
    fn handle(&self, request: Request) -> Reply {
        let find = |name: &str| self.0.iter().find(|(key, _)| *key == name).map(|(_, f)| f);
        match request {
            Request::DescribeStructured {} => Reply::Structured(Default::default()),
            Request::ReadStructured { .. } => Reply::Error("unknown structured source".into()),
            Request::Commands {} => Reply::Commands(vec![]),
            Request::Call { .. } => Reply::Error("unknown command".into()),
            Request::Preview { .. } | Request::Deliver { .. } | Request::Describe {} => {
                Reply::Error("no discovery metadata".into())
            }
            Request::Discover {} => Reply::Functions(
                self.0
                    .iter()
                    .map(|(name, f)| Function {
                        name: name.to_string(),
                        signature: match f {
                            Handler::Read(_) => Signature::ReadI64,
                            Handler::Write(_) => Signature::WriteI64,
                        },
                    })
                    .collect(),
            ),
            Request::Read { name } => {
                if let Some(Handler::Read(f)) = find(&name) {
                    Reply::Value(f())
                } else {
                    Reply::Error("read denied".into())
                }
            }
            Request::Write { name, value } => {
                if let Some(Handler::Write(f)) = find(&name) {
                    Reply::Accepted(f(value))
                } else {
                    Reply::Error("write denied".into())
                }
            }
        }
    }

    /// Private pipe for a trusted parent process. Each line is one JSON request.
    pub fn serve(&self, input: impl BufRead, output: impl Write) -> io::Result<()> {
        serve_frames(input, output, |req| self.handle(req))
    }
}
pub fn serve_frames<T: serde::de::DeserializeOwned, R: Serialize>(
    input: impl BufRead,
    mut output: impl Write,
    mut handle: impl FnMut(T) -> R,
) -> io::Result<()> {
    use io::Read;
    let mut input = input;
    loop {
        let mut line = Vec::new();
        let n = input
            .by_ref()
            .take(MAX_REQUEST as u64 + 1)
            .read_until(b'\n', &mut line)?;
        if n == 0 {
            return Ok(());
        }
        if n > MAX_REQUEST || !line.ends_with(b"\n") {
            return Err(io::Error::other("invalid frame"));
        }
        match serde_json::from_slice(&line) {
            Ok(req) => serde_json::to_writer(&mut output, &handle(req))?,
            Err(_) => serde_json::to_writer(&mut output, &Reply::Error("invalid request".into()))?,
        }
        writeln!(output)?;
        output.flush()?;
    }
}

/// The host chooses exposure. Wire names come from Rust identifiers.
#[macro_export]
macro_rules! expose {
    (read [$($r:ident),* $(,)?], write [$($w:ident),* $(,)?])=>{
        $crate::Host::new(vec![
            $((stringify!($r),$crate::Handler::Read($r)),)*
            $((stringify!($w),$crate::Handler::Write($w)),)*
        ])
    }
}
