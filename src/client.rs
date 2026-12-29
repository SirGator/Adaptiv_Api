//! Synchronous JSON lines client for trusted local programs.
use crate::{Function, Reply, Request};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    process::{Child, ChildStdout, Command, Stdio},
};

const MAX_REPLY: usize = 1024 * 1024;

/// One child process per session. Use `finish` to close stdin and verify exit.
pub struct LocalClient {
    pub(crate) session: u64,
    process: Child,
    replies: BufReader<ChildStdout>,
}

impl LocalClient {
    pub fn spawn(cmd: &mut Command) -> io::Result<Self> {
        let mut process = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        let replies = BufReader::new(process.stdout.take().expect("piped stdout"));
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Ok(Self {
            process,
            replies,
            session: NEXT.fetch_add(1, Ordering::Relaxed),
        })
    }

    /// One framed exchange, also usable for demo-specific commands.
    pub fn exchange<R: DeserializeOwned>(&mut self, req: &impl Serialize) -> io::Result<R> {
        let bytes = serde_json::to_vec(req)?;
        if bytes.len() >= crate::native::MAX_REQUEST {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "request too long",
            ));
        }
        let input = self.process.stdin.as_mut().expect("piped stdin");
        input.write_all(&bytes)?;
        input.write_all(b"\n")?;
        input.flush()?;
        let mut frame = Vec::new();
        let size = self
            .replies
            .by_ref()
            .take(MAX_REPLY as u64 + 1)
            .read_until(b'\n', &mut frame)?;
        if size > MAX_REPLY || !frame.ends_with(b"\n") {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid response frame",
            ));
        }
        Ok(serde_json::from_slice(&frame)?)
    }

    pub fn request(&mut self, request: Request) -> io::Result<Reply> {
        self.exchange(&request)
    }

    pub fn discover(&mut self) -> io::Result<Vec<Function>> {
        match self.request(Request::Discover {})? {
            Reply::Functions(list) => Ok(list),
            _ => Err(io::Error::other("discovery failed")),
        }
    }

    pub fn describe(&mut self) -> io::Result<Vec<crate::Channel>> {
        match self.request(Request::Describe {})? {
            Reply::Channels(list) => Ok(list),
            _ => Err(io::Error::other("description unavailable")),
        }
    }

    pub fn read(&mut self, name: &str) -> io::Result<i64> {
        match self.request(Request::Read {
            name: name.to_owned(),
        })? {
            Reply::Value(value) => Ok(value),
            _ => Err(io::Error::other("read failed")),
        }
    }

    pub fn write(&mut self, name: &str, value: i64) -> io::Result<()> {
        match self.request(Request::Write {
            name: name.to_owned(),
            value,
        })? {
            Reply::Accepted(true) => Ok(()),
            _ => Err(io::Error::other("write rejected")),
        }
    }

    pub fn finish(mut self) -> io::Result<()> {
        drop(self.process.stdin.take());
        if !self.process.wait()?.success() {
            return Err(io::Error::other("host failed"));
        }
        Ok(())
    }
}

impl Drop for LocalClient {
    fn drop(&mut self) {
        if self.process.stdin.is_some() {
            let _ = self.process.kill();
            let _ = self.process.wait();
        }
    }
}
