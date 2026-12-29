use autoapi::LocalClient;
use std::{env, io, process::Command};

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let usage = || io::Error::other("autoapi-call [[--execute] NAME JSON] -- PROGRAM [ARGS...]");
    let split = args.iter().position(|a| a == "--").ok_or_else(usage)?;
    let call = match &args[..split] {
        [] => None,
        [name, json] => Some((name, json, false)),
        [flag, name, json] if flag == "--execute" => Some((name, json, true)),
        _ => return Err(usage()),
    };
    let (program, params) = args[split + 1..].split_first().ok_or_else(usage)?;
    let mut client = LocalClient::spawn(Command::new(program).args(params))?;
    let specs = client.commands()?;
    if let Some((name, json, execute)) = call {
        let spec = specs
            .iter()
            .find(|c| c.name == *name)
            .ok_or_else(|| io::Error::other("unknown command"))?;
        let args = serde_json::from_str(json)?;
        let value = if execute {
            client.execute_command(spec, &args)?
        } else {
            client.preview_command(spec, &args)?
        };
        println!("{}", serde_json::json!({"executed":execute,"value":value}));
    } else {
        println!("{}", serde_json::to_string_pretty(&specs)?);
    }
    client.finish()
}
