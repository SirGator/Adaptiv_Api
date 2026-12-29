//! Exercise automatic coupling with the local sensor fixture and any of
//! the two simulation targets. No channel names or pairings are configured.
use autoapi::{Bridge, LocalClient, Reply};
use serde_json::json;
use std::{env, io, process::Command};

fn main() -> io::Result<()> {
    let mut args = env::args().skip(1);
    let target_name = args.next().unwrap_or_else(|| "greenhouse".into());
    let updates = match args.next().as_deref() {
        Some("--updates") if args.next().is_none() => true,
        None => false,
        _ => return Err(io::Error::other("expected [greenhouse|mixer] [--updates]")),
    };
    if !matches!(target_name.as_str(), "greenhouse" | "mixer") {
        return Err(io::Error::other("expected greenhouse or mixer"));
    }
    let dir = env::current_exe()?
        .parent()
        .ok_or_else(|| io::Error::other("missing binary directory"))?
        .to_owned();
    let mut source = LocalClient::spawn(&mut Command::new(
        dir.join(format!("sensor{}", env::consts::EXE_SUFFIX)),
    ))?;
    let mut target = LocalClient::spawn(&mut Command::new(
        dir.join(format!("{target_name}{}", env::consts::EXE_SUFFIX)),
    ))?;
    let mut bridge = Bridge::discover(&mut source, &mut target)?;
    println!("Sensor V1 → {target_name} V1");
    run(&mut bridge, &mut source, &mut target, &target_name)?;
    if updates {
        update(&mut source, 2)?;
        update(&mut target, 2)?;
        println!("Sensor V2 → {target_name} V2");
        run(&mut bridge, &mut source, &mut target, &target_name)?;
        update(&mut source, 3)?;
        println!("Sensor V3 → {target_name} V2");
        run(&mut bridge, &mut source, &mut target, &target_name)?;
    }
    source.finish()?;
    target.finish()
}

fn update(client: &mut LocalClient, revision: u8) -> io::Result<()> {
    match client.exchange(&json!({"update":revision}))? {
        Reply::Accepted(true) => Ok(()),
        _ => Err(io::Error::other("update rejected")),
    }
}

fn run(
    bridge: &mut Bridge,
    source: &mut LocalClient,
    target: &mut LocalClient,
    target_name: &str,
) -> io::Result<()> {
    bridge.observe(source, target)?;
    for (name, reason) in bridge.refused() {
        let reason = match reason {
            autoapi::Refusal::UnknownMeaningOrUnit => "Größe oder Einheit unbekannt",
            autoapi::Refusal::MissingTarget => "keine passende Zielgröße",
            autoapi::Refusal::Ambiguous => "mehrdeutig",
            autoapi::Refusal::ReadOnly => "Ziel nur lesbar",
        };
        println!("Übersprungen   {name} ({reason})");
    }
    if !bridge.proposals().is_empty() {
        for _ in 1..7 {
            if bridge.ready() {
                break;
            }
            let Reply::Accepted(true) = source.exchange(&json!({"op":"advance"}))? else {
                return Err(io::Error::other("sensor did not advance"));
            };
            bridge.observe(source, target)?;
        }
        if !bridge.ready() {
            return Err(io::Error::other("too few distinct effects"));
        }
        let names: Vec<_> = bridge
            .proposals()
            .iter()
            .map(|p| {
                (
                    p.source.name.clone(),
                    p.target.name.clone(),
                    p.confirmations(),
                )
            })
            .collect();
        for (src, dest, count) in names {
            let autoapi::TransferReceipt { input, value } =
                bridge.transfer_with_receipt(source, target, &src)?;
            println!("Bestätigt      {src} ({input}) → {dest} ({value}), {count} Beobachtungen");
        }
    }
    let count = bridge.proposals().len();
    let noun = if count == 1 {
        "Übertragung"
    } else {
        "Übertragungen"
    };
    println!("{count} {noun} an {target_name}");
    Ok(())
}
