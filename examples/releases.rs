//! Build separate fixed releases and exercise each through the same local client.
//! The only programs run here are the two isolated simulations in this workspace.
use autoapi::{Adaptation, LocalClient, Reply, Request, Signature};
use serde::Deserialize;
use serde_json::json;
use std::{
    env::consts::EXE_SUFFIX,
    fs::{self, OpenOptions},
    io,
    path::{Path, PathBuf},
    process::Command,
};

const APPS: [&str; 2] = ["mixer", "greenhouse"];

fn binary(dir: &Path, app: &str, version: u8) -> PathBuf {
    dir.join(format!("{app}-v{version}{EXE_SUFFIX}"))
}

fn compile(target: &Path, dir: &Path, version: u8) -> io::Result<()> {
    let status = Command::new(env!("CARGO"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env("NERVA_DUMMY_REVISION", version.to_string())
        .args([
            "build",
            "--offline",
            "--locked",
            "--quiet",
            "--bin",
            "mixer",
            "--bin",
            "greenhouse",
        ])
        .arg("--target-dir")
        .arg(target)
        .status()?;
    if !status.success() {
        return Err(io::Error::other("Build fehlgeschlagen"));
    }
    for app in APPS {
        fs::copy(
            target.join("debug").join(format!("{app}{EXE_SUFFIX}")),
            binary(dir, app, version),
        )?;
    }
    Ok(())
}

#[derive(Deserialize)]
struct Status {
    version: u8,
    adaptation: Adaptation,
}

fn exercise(dir: &Path, app: &str, version: u8, frames: usize) -> io::Result<()> {
    let mut client = LocalClient::spawn(
        Command::new(binary(dir, app, version))
            .arg("--store")
            .arg(dir),
    )?;
    let status: Status = client.exchange(&json!({"op":"status"}))?;
    assert_eq!(status.version, version);
    let r = status.adaptation;
    assert_eq!(r.learning_frames, frames);
    let other = if version == 1 { 2 } else { 1 };
    let blocked: Reply = client.exchange(&json!({"update": other}))?;
    assert!(matches!(blocked, Reply::Error(reason) if reason.contains("fixed revision")));
    let functions = client.discover()?;
    let readers: Vec<_> = functions
        .iter()
        .filter(|f| f.signature == Signature::ReadI64)
        .collect();
    let writable = r.added.len() + r.retrained.len() + r.reused.len();
    assert_eq!(readers.len(), writable + r.read_only.len());
    assert_eq!(functions.len(), readers.len() + writable);
    assert_eq!(r.read_only.len(), usize::from(version == 6));
    let mut expected = Vec::new();
    let mut names = Vec::new();
    // Ten is a valid test value on every writable channel of both simulations.
    for reader in &readers {
        let writer = format!("set_{}", reader.name);
        let exposed = functions
            .iter()
            .any(|f| f.signature == Signature::WriteI64 && f.name == writer);
        if exposed {
            client.write(&writer, 10)?;
            names.push(reader.name.clone());
            expected.push(10);
        } else {
            assert!(r.read_only.contains(&reader.name));
            expected.push(client.read(&reader.name)?);
            let denial = client.request(Request::Write {
                name: writer,
                value: 10,
            })?;
            assert!(matches!(denial, Reply::Accepted(false)));
            names.push(format!("{} (nur lesen)", reader.name));
        }
    }
    for (reader, value) in readers.iter().zip(expected) {
        assert_eq!(client.read(&reader.name)?, value);
    }
    client.finish()?;
    println!(
        "{app:11} V{version}    {:>5} {:>8} {:>5} {:>8} {:>7} {:>6}   {}",
        r.reused.len(),
        r.retrained.len(),
        r.added.len(),
        r.removed.len(),
        r.learning_frames,
        r.probe_calls,
        names.join(", ")
    );
    Ok(())
}

fn reject_bad_release(dir: &Path, app: &str) -> io::Result<()> {
    let path = dir.join(format!("{app}.adapter.json"));
    let previous = fs::read(&path)?;
    let bad = Command::new(binary(dir, app, 3))
        .arg("--store")
        .arg(dir)
        .output()?;
    assert!(!bad.status.success());
    let message = String::from_utf8_lossy(&bad.stderr);
    assert!(
        message.contains("ambiguous or unverified mapping")
            || message.contains("inconsistent transformation"),
        "{message}"
    );
    assert_eq!(fs::read(path)?, previous);
    println!("{app:11} V3   abgelehnt, V2 wird erneut gestartet");
    exercise(dir, app, 2, 0)
}

fn main() -> io::Result<()> {
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/releases-test");
    fs::create_dir_all(&target)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(target.join("run.lock"))?;
    lock.try_lock()?;
    let dir = tempfile::tempdir_in(&target)?;
    println!("Programm    API  Behalten Geändert   Neu Entfernt Lernen Proben   Geprüfte Kanäle");
    for version in 1..=6 {
        compile(&target, dir.path(), version)?;
        for app in APPS {
            match version {
                3 => reject_bad_release(dir.path(), app)?,
                1 => exercise(dir.path(), app, 1, 6)?,
                2 => exercise(dir.path(), app, 2, 9)?,
                5 => {
                    exercise(dir.path(), app, 5, 3)?;
                    exercise(dir.path(), app, 5, 0)?;
                }
                6 => exercise(dir.path(), app, 6, 0)?,
                _ => exercise(dir.path(), app, version, 3)?,
            }
        }
    }
    for app in APPS {
        exercise(dir.path(), app, 4, 0)?;
    }
    println!("Lernen zählt NERVA-Lernschritte. Proben zählt Aufrufe auf isolierten Kopien.");
    Ok(())
}
