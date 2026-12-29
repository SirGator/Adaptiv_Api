//! Update control and diagnostics exist only in the two simulations.
use autoapi::{Adaptation, Adapter, AdapterStore, AdaptiveHost, Reply, Request, serve_frames};
use serde::{Deserialize, Serialize};
use std::{io, path::PathBuf};

// Only the release experiment pins the registry at compile time. Cargo
// tracks option_env! changes and rebuilds both programs between revisions.
pub const FIXED: Option<u8> = match option_env!("NERVA_DUMMY_REVISION") {
    None => None,
    Some(v) => match v.as_bytes() {
        [digit @ b'1'..=b'6'] => Some(*digit - b'0'),
        _ => panic!("NERVA_DUMMY_REVISION must be 1 through 6"),
    },
};

#[derive(Deserialize)]
#[serde(untagged)]
enum Command {
    Api(Request),
    Control(Update),
    Inspect(Inspect),
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    update: u8,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Inspect {
    Status {},
}

#[derive(Serialize)]
#[serde(untagged)]
enum Response {
    Api(Reply),
    Status { version: u8, adaptation: Adaptation },
}

pub trait Running<S> {
    fn state_copy(&self) -> S;
    fn adapter(&self) -> Adapter;
    fn report(&self) -> &Adaptation;
    fn call(&mut self, request: Request) -> Reply;
}
impl<S: Clone, const N: usize> Running<S> for AdaptiveHost<S, N> {
    fn state_copy(&self) -> S {
        self.state().clone()
    }
    fn adapter(&self) -> Adapter {
        self.adapter()
    }
    fn report(&self) -> &Adaptation {
        self.adaptation()
    }
    fn call(&mut self, request: Request) -> Reply {
        self.handle(request)
    }
}
pub type Build<S> = Result<Box<dyn Running<S>>, &'static str>;

#[derive(Default)]
struct Options {
    revision: Option<u8>,
    directory: Option<PathBuf>,
}

impl Options {
    fn parse() -> io::Result<Self> {
        let mut args = std::env::args_os().skip(1);
        let mut options = Self::default();
        let usage = || {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected [--revision NUMBER] [--store DIRECTORY]",
            )
        };
        while let Some(flag) = args.next() {
            let value = args.next().ok_or_else(usage)?;
            if flag == "--revision" && options.revision.is_none() {
                options.revision = Some(
                    value
                        .to_str()
                        .ok_or_else(usage)?
                        .parse()
                        .map_err(|_| usage())?,
                );
            } else if flag == "--store" && options.directory.is_none() && !value.is_empty() {
                options.directory = Some(value.into());
            } else {
                return Err(usage());
            }
        }
        Ok(options)
    }
}

pub fn run<S: Default>(build: fn(S, u8, &Adapter) -> Build<S>) -> io::Result<()> {
    let options = Options::parse()?;
    if FIXED.is_some() && options.revision.is_some() {
        return Err(io::Error::other("this build has a fixed revision"));
    }
    let mut store = options
        .directory
        .map(|dir| AdapterStore::open(dir, env!("CARGO_BIN_NAME")))
        .transpose()?;
    // A checkpoint never selects which registry the host exposes.
    let mut version = FIXED.or(options.revision).unwrap_or(1);
    let empty = Adapter::default();
    let previous = store.as_ref().map_or(&empty, AdapterStore::adapter);
    let mut active = build(S::default(), version, previous).map_err(io::Error::other)?;
    if let Some(store) = &mut store {
        store.save(version.into(), &active.adapter())?;
    }
    serve_frames(io::stdin().lock(), io::stdout().lock(), |cmd| match cmd {
        Command::Api(req) => Response::Api(active.call(req)),
        Command::Inspect(Inspect::Status {}) => Response::Status {
            version,
            adaptation: active.report().clone(),
        },
        Command::Control(Update { update }) => {
            if FIXED.is_some() {
                return Response::Api(Reply::Error("this build has a fixed revision".into()));
            }
            if update == version {
                return Response::Api(Reply::Accepted(true));
            }
            match build(active.state_copy(), update, &active.adapter()) {
                Ok(next) => {
                    if let Some(store) = &mut store
                        && let Err(e) = store.save(update.into(), &next.adapter())
                    {
                        return Response::Api(Reply::Error(format!("adapter save failed: {e}")));
                    }
                    active = next;
                    version = update;
                    Response::Api(Reply::Accepted(true))
                }
                Err(reason) => Response::Api(Reply::Error(reason.into())),
            }
        }
    })
}
