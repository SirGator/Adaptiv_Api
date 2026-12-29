use autoapi::{Function, LocalClient, Signature};
use std::{io, process::Command};

fn unique(list: &[Function], sig: Signature) -> io::Result<String> {
    let mut matches = list.iter().filter(|f| f.signature == sig);
    match (matches.next(), matches.next()) {
        (Some(f), None) => Ok(f.name.clone()),
        _ => Err(io::Error::other("missing or ambiguous function")),
    }
}
fn main() -> io::Result<()> {
    let mut all = std::env::args().skip(1);
    let mut args = all.by_ref().take_while(|a| a != "--");
    let program = args
        .next()
        .ok_or_else(|| io::Error::other("probe PROGRAM [VALUE [CHANNEL]] [-- HOST_ARGS...]"))?;
    let value = args
        .next()
        .map(|v| v.parse::<i64>())
        .transpose()
        .map_err(io::Error::other)?;
    let channel = args.next();
    if args.next().is_some() {
        return Err(io::Error::other("too many arguments"));
    }
    let mut client = LocalClient::spawn(Command::new(program).args(all))?;
    let list = client.discover()?;
    if value.is_none()
        && list
            .iter()
            .filter(|f| f.signature == Signature::ReadI64)
            .count()
            > 1
    {
        for f in list.iter().filter(|f| f.signature == Signature::ReadI64) {
            let v = client.read(&f.name)?;
            println!("{}() = {v}", f.name);
        }
        return client.finish();
    }
    let selected = |sig, key: &str| {
        if channel.is_none() {
            return unique(&list, sig);
        }
        if list
            .iter()
            .filter(|f| f.signature == sig && f.name == key)
            .count()
            != 1
        {
            return Err(io::Error::other("unknown or ambiguous channel"));
        }
        Ok(key.to_string())
    };
    let name = selected(Signature::ReadI64, channel.as_deref().unwrap_or_default())?;
    let before = client.read(&name)?;
    println!("{name}() = {before}");
    if let Some(value) = value {
        let writer = selected(Signature::WriteI64, &format!("set_{name}"))?;
        client.write(&writer, value)?;
        println!("{writer}({value})");
        let after = client.read(&name)?;
        println!("{name}() = {after}");
        if after != value {
            return Err(io::Error::other("readback mismatch"));
        }
    }
    client.finish()
}

#[test]
fn ambiguous_writes_are_rejected() {
    let functions = ["a", "b"].map(|name| Function {
        name: name.into(),
        signature: Signature::WriteI64,
    });
    assert!(unique(&functions, Signature::WriteI64).is_err());
    assert!(unique(&functions, Signature::ReadI64).is_err());
}
