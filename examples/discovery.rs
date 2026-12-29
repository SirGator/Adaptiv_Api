//! Automatic discovery at one module boundary. No registration lists.
use autoapi::{Datum, Discover, Event, Policy, Survey, observe_state};

fn display(value: Datum) -> String {
    match value {
        Datum::Integer(v) => v.to_string(),
        Datum::Float(v) => v.to_string(),
        Datum::Bool(v) => v.to_string(),
        Datum::Unit => "()".into(),
    }
}

autoapi::discover_file!(mod device, "examples/device/station.rs");

fn main() -> Result<(), &'static str> {
    println!("Automatisch entdeckte Funktionen");
    for method in device::autoapi_functions()
        .into_iter()
        .chain(device::Station::inventory())
    {
        println!("  {}  [{:?}]", method.signature, method.role);
    }

    // Ordinary calls, chosen by the application. No experimental writes.
    let mut device = device::Station::default();
    let (ok, trace) = observe_state(&mut device, &Policy::read_only(), |station| {
        let _ = device::get_temperature();
        station.pulse(4)
    });
    assert!(ok);
    println!("Beobachteter Programmlauf");
    for event in trace.events {
        match event {
            Event::Call {
                id,
                parent,
                method,
                inputs,
                output,
                ..
            } => {
                let origin = parent
                    .map(|n| format!(" aus Aufruf {n}"))
                    .unwrap_or_default();
                let inputs = inputs
                    .into_iter()
                    .map(display)
                    .collect::<Vec<_>>()
                    .join(", ");
                let output = output.map(display).unwrap_or_else(|| "abgebrochen".into());
                println!("  {id}  {method}({inputs}) → {output}{origin}");
            }
            Event::Transition {
                channel,
                before,
                after,
            } => {
                println!("  {channel} änderte sich von {before} auf {after}");
            }
            _ => {}
        }
    }
    // Normal work of the application, using inputs disjoint from the
    // controlled probes. No writer names are supplied to AutoAPI.
    let mut survey = Survey::new(Policy::isolated());
    for step in 17..=21 {
        let (accepted, _) = survey.observe(&mut device, |s| s.pulse(step));
        assert!(accepted);
        println!(
            "  Beobachtung {} von 5  |  {}",
            step - 16,
            if survey.hypotheses().is_empty() {
                "weitere Daten nötig"
            } else {
                "Kandidat gefunden"
            }
        );
    }
    // This state has no shared mutable data or external effects.
    let mut api = survey.verify(device)?;
    println!("Auf unabhängigen Kopien geprüft");
    for effect in api.effects() {
        let (quantity, unit) = effect.meaning.resolved().ok_or("unresolved meaning")?;
        println!(
            "  {}(x) → {} = {} × x + {}  ({quantity:?}, {unit:?}), {} akzeptierte Proben",
            effect.writer, effect.channel, effect.slope, effect.offset, effect.accepted_probes
        );
    }
    assert_eq!(api.state().sample(), 52);
    assert_eq!(api.adaptation().read_only, ["status"]);
    let channel = api
        .describe()
        .into_iter()
        .find(|c| c.writable)
        .ok_or("missing channel")?;
    assert!(api.set(&channel.name, 30));
    assert!(!api.set(&channel.name, 31));
    assert_eq!(api.state().sample(), 30);
    println!(
        "{} wurde auf 30 gesetzt. 31 ist nicht darstellbar. status bleibt nur lesbar.",
        channel.name
    );
    Ok(())
}
