use crate::{
    Adaptation, Adapter, ConsolidatedContact, Coupling, Function, Reply, Request, Signature,
    adapter::{BindingSchema, Link},
    evidence::Evidence,
    native::serve_frames,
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

impl Route {
    pub(crate) fn accepted_probes(self) -> u32 {
        self.accepted_mask.count_ones()
    }
}

/// Only for isolated value state. Callbacks must have no external effects.
/// A Clone implementation sharing mutable storage is unsuitable.
pub struct AdaptiveHost<S, const N: usize>(AutoApi<S>);

/// A verified runtime with a dynamically discovered number of channels.
/// Readers with no verified writer remain read-only.
pub struct AutoApi<S> {
    state: S,
    readers: Vec<Reader<S>>,
    writers: Vec<Writer<S>>,
    routes: Vec<Route>,
    read_only: Vec<Reader<S>>,
    report: Adaptation,
    pub(crate) scope: crate::discovery::Scope<S>,
    pub(crate) effects: Vec<crate::Effect>,
}

// The host must provide pure readers and independent trial state. A failed
// trial is discarded in full. Live assignments stay outside this boundary.
// Panic hooks still run and panic=abort builds cannot recover.
pub(crate) fn isolated<T>(trial: impl FnOnce() -> T) -> Result<T, &'static str> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(trial))
        .map_err(|_| "isolated host operation panicked")
}

pub(crate) fn snapshot<S>(state: &S, readers: &[Reader<S>]) -> Vec<i64> {
    readers.iter().map(|(_, read)| read(state)).collect()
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
        AutoApi::calibrate(
            state,
            readers.into(),
            writers.into(),
            read_only.to_vec(),
            crate::discovery::Scope::manual(),
            previous,
            &[],
        )
        .map(Self)
    }

    pub fn adaptation(&self) -> &Adaptation {
        self.0.adaptation()
    }
    pub fn adapter(&self) -> Adapter {
        self.0.adapter()
    }
    pub fn route(&self, name: &str) -> Option<Route> {
        self.0.route(name)
    }
    pub fn values(&self) -> [i64; N] {
        std::array::from_fn(|i| (self.0.readers[i].1)(self.0.state()))
    }
    pub fn set(&mut self, name: &str, value: i64) -> bool {
        self.0.set(name, value)
    }
    pub fn state(&self) -> &S {
        self.0.state()
    }
    pub fn serve(&mut self, input: impl BufRead, output: impl Write) -> io::Result<()> {
        self.0.serve(input, output)
    }
    pub fn handle(&mut self, req: Request) -> Reply {
        self.0.handle(req)
    }
}

impl<S: Clone> AutoApi<S> {
    pub(crate) fn calibrate(
        state: S,
        candidates: Vec<Reader<S>>,
        writers: Vec<Writer<S>>,
        mut read_only: Vec<Reader<S>>,
        scope: crate::discovery::Scope<S>,
        previous: &Adapter,
        observed: &[crate::Hypothesis],
    ) -> Result<Self, &'static str> {
        let readers = &candidates;
        if writers.len() > readers.len() {
            return Err("more writers than eligible readers");
        }
        let mut names = std::collections::BTreeSet::new();
        for name in readers
            .iter()
            .chain(&read_only)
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
                .chain(&read_only)
                .any(|r| r.0.strip_prefix("set_") == Some(name))
        }) {
            return Err("conflicting public names");
        }

        let mut report = Adaptation::default();
        let preserves_read_only = |trial: &S| {
            read_only
                .iter()
                .all(|(_, read)| read(&state) == read(trial))
        };
        let baseline = if writers.is_empty() {
            Vec::new()
        } else {
            snapshot(&state, readers)
        };
        let mut network = Coupling::new(writers.len(), readers.len());
        let mut samples = Vec::with_capacity(writers.len());
        let mut retained = vec![None; writers.len()];

        for (i, &(writer, write)) in writers.iter().enumerate() {
            let rows = Evidence::collect(
                &state,
                readers,
                (writer, write),
                &baseline,
                |trial| {
                    if !scope.permits_change(writer, &state, trial) {
                        return Err("writer violates a host guard");
                    }
                    if !preserves_read_only(trial) {
                        return Err("writer changes a read-only channel");
                    }
                    Ok(())
                },
                &mut report,
            )?;
            // Names locate a candidate only. Always check its effects on the
            // entire current registry, including newly visible channels.
            if let Some(proposal) = observed.iter().find(|h| h.writer == writer) {
                let j = readers
                    .iter()
                    .position(|r| r.0 == proposal.channel)
                    .ok_or("observed channel is unavailable")?;
                if !rows.matches(j, baseline[j], proposal.slope, proposal.offset) {
                    return Err("isolated probes contradict observed behavior");
                }
                network
                    .retain(i, j, proposal.contact)
                    .map_err(|_| "invalid observed contact")?;
            } else if let Some(old) = previous.links.iter().find(|l| l.writer == writer)
                && let Some(j) = readers.iter().position(|r| r.0 == old.reader)
                && old.schema == BindingSchema::from_methods(&scope.methods, &old.reader, writer)
                && rows.agrees_with(old, j, baseline[j])
            {
                network
                    .retain(i, j, old.contact)
                    .map_err(|_| "invalid retained contact")?;
                retained[i] = Some(old);
            } else {
                rows.train(&mut network, i, &mut report)?;
            }
            samples.push(rows);
        }

        let mut routes = vec![None; readers.len()];
        // An explicitly read-only registry revokes every write path. There
        // is no network to verify in that case.
        if !writers.is_empty() {
            let map = network
                .verify(|i, j| samples[i].verifies(j))
                .map_err(|_| "ambiguous or unverified mapping")?;
            for (i, rows) in samples.iter().enumerate() {
                let j = map[i].target;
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
                    contact: map[i].contact,
                });
            }
        }
        let (readers, routes): (Vec<_>, Vec<_>) = candidates
            .into_iter()
            .zip(routes)
            .filter_map(|(reader, route)| {
                if let Some(route) = route {
                    Some((reader, route))
                } else {
                    read_only.push(reader);
                    None
                }
            })
            .unzip();
        report.read_only = read_only.iter().map(|r| r.0.to_owned()).collect();
        report.read_only.sort();
        for old in &previous.links {
            if !readers.iter().any(|r| r.0 == old.reader) {
                report.removed.push(old.reader.clone());
            }
        }
        report.reused.sort();
        report.retrained.sort();
        report.added.sort();
        report.removed.sort();
        Ok(Self {
            state,
            readers,
            writers,
            routes,
            read_only,
            report,
            scope,
            effects: Vec::new(),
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
                schema: BindingSchema::from_methods(&self.scope.methods, name, route.writer),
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
    pub fn values(&self) -> Vec<i64> {
        snapshot(&self.state, &self.readers)
    }
    pub fn set(&mut self, name: &str, value: i64) -> bool {
        self.try_write(name, value, crate::Phase::Commit).is_some()
    }

    /// The same checks guard simulated and live writes. Only the latter
    /// replace state, after observing the actual result on an isolated copy.
    fn try_write(&mut self, name: &str, value: i64, phase: crate::Phase) -> Option<(i64, i64)> {
        let j = self.readers.iter().position(|r| r.0 == name)?;
        let r = self.routes[j];
        let delta = i128::from(value) - r.offset;
        if delta % r.slope != 0 {
            return None;
        }
        let raw = i64::try_from(delta / r.slope).ok()?;
        let (next, before) = isolated(|| self.preview(j, r, value, raw)).ok()??;
        if phase == crate::Phase::Commit {
            self.state = next;
        }
        crate::observation::change(phase, r.writer, raw, self.readers[j].0, before, value);
        Some((before, value))
    }

    fn preview(&self, j: usize, r: Route, value: i64, raw: i64) -> Option<(S, i64)> {
        let mut next = self.state.clone();
        let mut expected = self.values();
        let before = expected[j];
        expected[j] = value;
        if !(self.writers[r.index].1)(&mut next, raw)
            || !self.scope.permits_change(r.writer, &self.state, &next)
        {
            return None;
        }
        let measured = snapshot(&next, &self.readers);
        if measured != expected
            || self
                .read_only
                .iter()
                .any(|(_, read)| read(&next) != read(&self.state))
        {
            return None;
        }
        Some((next, before))
    }

    fn transfer(&mut self, channel: crate::Channel, value: i64, phase: crate::Phase) -> Reply {
        if channel.meaning.resolved().is_none()
            || !channel.writable
            || !self.describe().contains(&channel)
        {
            return Reply::Error("unavailable or changed channel".into());
        }
        match self.try_write(&channel.name, value, phase) {
            Some((before, after)) => Reply::Effect {
                name: channel.name,
                before,
                after,
            },
            None => Reply::Error("unrepresentable or rejected value".into()),
        }
    }

    pub fn serve(&mut self, input: impl BufRead, output: impl Write) -> io::Result<()> {
        serve_frames(input, output, |req| self.handle(req))
    }
    pub fn state(&self) -> &S {
        &self.state
    }
    pub fn handle(&mut self, req: Request) -> Reply {
        match req {
            Request::DescribeStructured {} => Reply::Structured(Default::default()),
            Request::ReadStructured { .. } => Reply::Error("unknown structured source".into()),
            Request::Commands {} => Reply::Commands(vec![]),
            Request::Call { .. } => Reply::Error("unknown command".into()),
            Request::Preview { channel, value } => {
                self.transfer(channel, value, crate::Phase::Probe)
            }
            Request::Deliver { channel, value } => {
                self.transfer(channel, value, crate::Phase::Commit)
            }
            Request::Describe {} if self.scope.methods.is_empty() => {
                Reply::Error("no discovery metadata".into())
            }
            Request::Describe {} => Reply::Channels(self.describe()),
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
                .and_then(|r| isolated(|| (r.1)(&self.state)).ok().map(Reply::Value))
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
