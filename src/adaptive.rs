use crate::{
    Adaptation, Adapter, ConsolidatedContact, Experiment, Function, Reply, Request, Signature,
    adapter::Link, evidence::Evidence, native::serve_frames,
};
use std::io::{self, BufRead, Write};

pub type Reader<S> = (&'static str, fn(&S) -> i64);
pub type Writer<S> = (&'static str, fn(&mut S, i64) -> bool);

#[derive(Debug, Clone, Copy)]
pub struct Route {
    pub writer: &'static str,
    pub slope: i128,
    pub offset: i128,
    index: usize,
    contact: ConsolidatedContact,
    accepted_mask: u16,
}

/// Only for isolated value state. Callbacks must have no external effects.
/// A Clone implementation sharing mutable storage is unsuitable.
pub struct AdaptiveHost<S, const N: usize> {
    state: S,
    readers: [Reader<S>; N],
    writers: [Writer<S>; N],
    routes: [Route; N],
    read_only: Vec<Reader<S>>,
    report: Adaptation,
}

pub(crate) fn snapshot<S, const N: usize>(state: &S, readers: &[Reader<S>; N]) -> [i64; N] {
    readers.map(|(_, read)| read(state))
}

impl<S: Clone, const N: usize> AdaptiveHost<S, N> {
    pub fn learn(
        state: S,
        readers: [Reader<S>; N],
        writers: [Writer<S>; N],
    ) -> Result<Self, &'static str> {
        Self::adapt(state, readers, writers, &Adapter::default())
    }

    /// Build a separate candidate. No registration or state in the previous host
    /// is changed, even if a probe or the global verification fails.
    pub fn adapt(
        state: S,
        readers: [Reader<S>; N],
        writers: [Writer<S>; N],
        previous: &Adapter,
    ) -> Result<Self, &'static str> {
        Self::adapt_with_read_only(state, readers, writers, &[], previous)
    }

    /// The host declares read-only channels independently of any old adapter.
    /// They cannot become learning targets, and writes must preserve them.
    pub fn adapt_with_read_only(
        state: S,
        readers: [Reader<S>; N],
        writers: [Writer<S>; N],
        read_only: &[Reader<S>],
        previous: &Adapter,
    ) -> Result<Self, &'static str> {
        let mut names = std::collections::BTreeSet::new();
        for name in readers
            .iter()
            .chain(read_only)
            .map(|r| r.0)
            .chain(writers.iter().map(|w| w.0))
        {
            if name.is_empty() || !names.insert(name) {
                return Err("duplicate or empty name");
            }
        }
        if names.is_empty() {
            return Err("empty registry");
        }
        if readers.iter().any(|(name, _)| {
            readers
                .iter()
                .chain(read_only)
                .any(|r| r.0.strip_prefix("set_") == Some(name))
        }) {
            return Err("conflicting public names");
        }

        let mut report = Adaptation {
            read_only: read_only.iter().map(|r| r.0.to_owned()).collect(),
            ..Adaptation::default()
        };
        report.read_only.sort();
        let preserves_read_only = |trial: &S| {
            read_only
                .iter()
                .all(|(_, read)| read(&state) == read(trial))
        };
        let baseline = snapshot(&state, &readers);
        let mut network = Experiment::<N>::default();
        let mut samples = Vec::with_capacity(N);
        let mut retained = [None; N];

        for (i, &(writer, write)) in writers.iter().enumerate() {
            let rows = Evidence::collect(
                &state,
                &readers,
                write,
                &baseline,
                preserves_read_only,
                &mut report,
            )?;
            // Names locate a candidate only. Always check its effects on the
            // entire current registry, including newly visible channels.
            if let Some(old) = previous.links.iter().find(|l| l.writer == writer)
                && let Some(j) = readers.iter().position(|r| r.0 == old.reader)
                && rows.agrees_with(old, j, baseline[j])
            {
                network
                    .retain(i, j, old.contact)
                    .map_err(|_| "invalid retained contact")?;
                retained[i] = Some(old);
            } else {
                rows.train(&mut network, i, &mut report);
            }
            samples.push(rows);
        }

        let mut routes = [None; N];
        // An explicitly read-only registry revokes every write path. There
        // is no network to verify in that case.
        if N > 0 {
            let map = network
                .verify(|i, j| samples[i].verifies(j))
                .map_err(|_| "ambiguous or unverified mapping")?;
            for (i, rows) in samples.iter().enumerate() {
                let j = map.target(i).ok_or("missing target")?;
                let reader = readers[j].0;
                let (slope, offset) = if let Some(old) = retained[i] {
                    report.reused.push(reader.to_owned());
                    (old.slope, old.offset)
                } else {
                    let transform = rows.fit(j, baseline[j])?;
                    if previous.links.iter().any(|l| l.reader == reader) {
                        report.retrained.push(reader.to_owned());
                    } else {
                        report.added.push(reader.to_owned());
                    }
                    transform
                };
                routes[j] = Some(Route {
                    writer: writers[i].0,
                    slope,
                    offset,
                    index: i,
                    accepted_mask: rows.mask,
                    contact: map.contact(i).ok_or("missing contact")?,
                });
            }
        }
        for old in &previous.links {
            if !readers.iter().any(|r| r.0 == old.reader) {
                report.removed.push(old.reader.clone());
            }
        }
        report.reused.sort();
        report.retrained.sort();
        report.added.sort();
        report.removed.sort();
        // A verified bijection assigns every reader exactly once.
        Ok(Self {
            state,
            readers,
            writers,
            routes: routes.map(Option::unwrap),
            read_only: read_only.to_vec(),
            report,
        })
    }

    pub fn adaptation(&self) -> &Adaptation {
        &self.report
    }

    /// No state, function pointers or permissions are carried over.
    pub fn adapter(&self) -> Adapter {
        let mut links: Vec<_> = self
            .readers
            .iter()
            .zip(&self.routes)
            .map(|(&(name, _), route)| Link {
                reader: name.to_owned(),
                writer: route.writer.to_owned(),
                slope: route.slope,
                offset: route.offset,
                contact: route.contact,
                accepted_mask: route.accepted_mask,
            })
            .collect();
        links.sort_by(|a, b| a.reader.cmp(&b.reader));
        Adapter {
            links,
            read_only: self.report.read_only.clone(),
        }
    }

    pub fn route(&self, name: &str) -> Option<Route> {
        self.readers
            .iter()
            .position(|r| r.0 == name)
            .map(|j| self.routes[j])
    }
    /// In registration order, restricted to the writable channels.
    pub fn values(&self) -> [i64; N] {
        snapshot(&self.state, &self.readers)
    }
    pub fn set(&mut self, name: &str, value: i64) -> bool {
        let Some(j) = self.readers.iter().position(|r| r.0 == name) else {
            return false;
        };
        let r = self.routes[j];
        let delta = i128::from(value) - r.offset;
        if delta % r.slope != 0 {
            return false;
        }
        let Ok(raw) = i64::try_from(delta / r.slope) else {
            return false;
        };
        let mut expected = self.values();
        expected[j] = value;
        let mut next = self.state.clone();
        if !(self.writers[r.index].1)(&mut next, raw)
            || snapshot(&next, &self.readers) != expected
            || self
                .read_only
                .iter()
                .any(|(_, read)| read(&next) != read(&self.state))
        {
            return false;
        }
        self.state = next;
        true
    }
    pub fn serve(&mut self, input: impl BufRead, output: impl Write) -> io::Result<()> {
        serve_frames(input, output, |req| self.handle(req))
    }
    pub fn state(&self) -> &S {
        &self.state
    }
    pub fn handle(&mut self, req: Request) -> Reply {
        match req {
            Request::Discover {} => Reply::Functions(
                self.readers
                    .iter()
                    .flat_map(|(name, _)| {
                        [
                            Function {
                                name: name.to_string(),
                                signature: Signature::ReadI64,
                            },
                            Function {
                                name: format!("set_{name}"),
                                signature: Signature::WriteI64,
                            },
                        ]
                    })
                    .chain(self.read_only.iter().map(|(name, _)| Function {
                        name: name.to_string(),
                        signature: Signature::ReadI64,
                    }))
                    .collect(),
            ),
            Request::Read { name } => self
                .readers
                .iter()
                .chain(&self.read_only)
                .find(|r| r.0 == name)
                .map(|r| Reply::Value((r.1)(&self.state)))
                .unwrap_or_else(|| Reply::Error("read denied".into())),
            Request::Write { name, value } => Reply::Accepted(
                name.strip_prefix("set_")
                    .is_some_and(|key| self.set(key, value)),
            ),
        }
    }
}

/// Register isolated methods without specifying pairs, units or wire names.
#[macro_export]
macro_rules! adaptive_host {
    ($state:expr, $ty:ty, read_only [$($ro:ident),+ $(,)?] $(, previous = $previous:expr)? $(,)?) => {
        $crate::AdaptiveHost::adapt_with_read_only(
            $state, [], [], &[$((stringify!($ro), <$ty>::$ro)),+],
            $crate::adaptive_host!(@prior $($previous)?),
        )
    };
    ($state:expr, $ty:ty, read [$($r:ident),+ $(,)?], write [$($w:ident),+ $(,)?]
        $(, read_only [$($ro:ident),+ $(,)?])? $(, previous = $previous:expr)? $(,)?) => {
        $crate::AdaptiveHost::adapt_with_read_only(
            $state,
            [$((stringify!($r), <$ty>::$r)),+],
            [$((stringify!($w), <$ty>::$w)),+],
            &[$($((stringify!($ro), <$ty>::$ro)),+)?],
            $crate::adaptive_host!(@prior $($previous)?),
        )
    };
    (@prior) => { &$crate::Adapter::default() };
    (@prior $previous:expr) => { $previous };
}
