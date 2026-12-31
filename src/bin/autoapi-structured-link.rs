use autoapi::{LocalClient, preview_structured};
use serde_json::{Map, Value};
use std::{env, io, process::Command};

fn usage() -> io::Error {
    io::Error::other("autoapi-structured-link [--params JSON] SOURCE [ARGS...] -- TARGET [ARGS...]")
}

fn launch(args: &[String]) -> io::Result<LocalClient> {
    let (program, args) = args.split_first().ok_or_else(usage)?;
    LocalClient::spawn(Command::new(program).args(args))
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let (fixed, programs) = match args.as_slice() {
        [flag, json, rest @ ..] if flag == "--params" => {
            (serde_json::from_str::<Map<String, Value>>(json)?, rest)
        }
        [flag, ..] if flag == "--params" => return Err(usage()),
        rest => (Map::new(), rest),
    };
    let split = programs
        .iter()
        .position(|arg| arg == "--")
        .ok_or_else(usage)?;
    if split == 0 || split + 1 == programs.len() {
        return Err(usage());
    }
    let mut source = launch(&programs[..split])?;
    let mut target = launch(&programs[split + 1..])?;
    let result = preview_structured(&mut source, &mut target, &fixed)?;
    source.finish()?;
    target.finish()?;
    println!(
        "{} → {} ({} geprüfte Vorschauen)",
        result.source,
        result.command,
        result.observations.len()
    );
    for args in result.observations {
        println!("{args}");
    }
    Ok(())
}
