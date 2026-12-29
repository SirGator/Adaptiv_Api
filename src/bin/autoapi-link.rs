//! One local coupling trial between independently supplied adapters.
use autoapi::{Bridge, LocalClient};
use std::{env, io, process::Command, thread, time::Duration};

fn launch(args: &[String]) -> io::Result<LocalClient> {
    let (program, args) = args.split_first().ok_or_else(usage)?;
    LocalClient::spawn(Command::new(program).args(args))
}

fn usage() -> io::Error {
    io::Error::other("autoapi-link [--send SOURCE_CHANNEL] SOURCE [ARGS...] -- TARGET [ARGS...]")
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let (send, commands) = match args.as_slice() {
        [flag, name, rest @ ..] if flag == "--send" => (Some(name), rest),
        [flag, ..] if flag == "--send" => return Err(usage()),
        rest => (None, rest),
    };
    let split = commands.iter().position(|a| a == "--").ok_or_else(usage)?;
    if split == 0 || split + 1 == commands.len() {
        return Err(usage());
    }
    let mut source = launch(&commands[..split])?;
    let mut target = launch(&commands[split + 1..])?;
    let mut bridge = Bridge::discover(&mut source, &mut target)?;
    for (name, reason) in bridge.refused() {
        println!("{name}: {reason:?}");
    }
    for attempt in 0..20 {
        if bridge.proposals().is_empty() || bridge.observe(&mut source, &mut target)? {
            break;
        }
        if attempt < 19 {
            thread::sleep(Duration::from_millis(100));
        }
    }
    for p in bridge.proposals() {
        println!(
            "{} → {} ({}/5)",
            p.source.name,
            p.target.name,
            p.confirmations()
        );
    }
    if !bridge.ready() {
        return Err(io::Error::other("no verified coupling"));
    }
    if let Some(name) = send {
        let receipt = bridge.transfer_with_receipt(&mut source, &mut target, name)?;
        println!(
            "{name}: {} → {} (rückgelesen)",
            receipt.input, receipt.value
        );
    } else {
        println!("Nur Vorschau");
    }
    source.finish()?;
    target.finish()
}
