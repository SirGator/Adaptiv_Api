//! Inventory is passive. Only the host can choose to bind readers and
//! authorize experiments on isolated state.
use crate::{Adapter, AutoApi, Event, Trace, observation::unrecorded, observe};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Reader,
    ReadOnly,
    Writer,
    Metadata,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Parameter {
    pub name: &'static str,
    pub ty: &'static str,
}

/// Source-level metadata for the host. Static dependencies are hints, not
/// proof that a particular branch executed.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Method {
    pub name: &'static str,
    pub signature: &'static str,
    /// First non-empty literal documentation line. Kept local to the host.
    pub summary: &'static str,
    pub parameters: &'static [Parameter],
    pub output: &'static str,
    pub role: Role,
    pub traced: bool,
    pub fields: &'static [&'static str],
    pub calls: &'static [&'static str],
    pub direct_field: Option<&'static str>,
    pub versions: &'static [u8],
}

#[doc(hidden)]
pub enum Callback<S> {
    Read(fn(&S) -> i64),
    Write(fn(&mut S, i64) -> bool),
    Metadata,
}

pub struct Registry<S>(Vec<(Method, Callback<S>)>);

impl<S> Default for Registry<S> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<S> Registry<S> {
    #[doc(hidden)]
    pub fn push(&mut self, method: Method, callback: Callback<S>) {
        self.0.push((method, callback));
    }

    pub fn inventory(&self) -> impl Iterator<Item = &Method> {
        self.0.iter().map(|(method, _)| method)
    }
}

/// Implemented by `#[autoapi::discover]` on an inherent impl or inline module.
pub trait Discover: Sized {
    fn registry() -> Registry<Self>;
    fn inventory() -> Vec<Method> {
        Self::registry().inventory().copied().collect()
    }
}

/// The default permits reading public getters only. Use `isolated` only
/// for pure simulations without external effects or shared mutable state.
#[derive(Debug, Clone)]
pub struct Policy<S> {
    writes: bool,
    version: Option<u8>,
    filters: Vec<fn(&Method) -> bool>,
    guards: Vec<fn(&str, &S, &S) -> bool>,
}

impl<S> Default for Policy<S> {
    fn default() -> Self {
        Self {
            writes: false,
            version: None,
            filters: Vec::new(),
            guards: Vec::new(),
        }
    }
}

impl<S> Policy<S> {
    pub fn read_only() -> Self {
        Self::default()
    }
    pub fn isolated() -> Self {
        Self {
            writes: true,
            ..Self::default()
        }
    }
    /// Restrict the scope before running callbacks. All filters must agree.
    pub fn filter(mut self, permit: fn(&Method) -> bool) -> Self {
        self.filters.push(permit);
        self
    }

    /// Require an additional state invariant on every successful trial and
    /// before every commit. Arguments are writer name, old state and clone.
    /// Guards must be pure. They cannot undo external side effects.
    pub fn guard(mut self, permit: fn(&str, &S, &S) -> bool) -> Self {
        self.guards.push(permit);
        self
    }

    pub fn revision(mut self, revision: u8) -> Self {
        self.version = Some(revision);
        self
    }

    pub(crate) fn permits(&self, method: &Method) -> bool {
        (method.versions.is_empty() || self.version.is_some_and(|v| method.versions.contains(&v)))
            && self.filters.iter().all(|permit| permit(method))
    }
}

pub(crate) struct Scope<S> {
    pub methods: Vec<Method>,
    pub revision: Option<u8>,
    guards: Vec<fn(&str, &S, &S) -> bool>,
}

impl<S> Scope<S> {
    pub fn manual() -> Self {
        Self {
            methods: Vec::new(),
            revision: None,
            guards: Vec::new(),
        }
    }
    pub fn permits_change(&self, writer: &str, old: &S, new: &S) -> bool {
        self.guards.iter().all(|permit| permit(writer, old, new))
    }
}

/// Run a host operation once, recording its calls and the net change of
/// approved numeric getters. Requires pure getters. The only invocation of
/// mutable methods is by the host inside `run`, even with an isolated policy.
/// The policy filters snapshot readers. As with [observe], use
/// `#[autoapi(skip)]` to exclude a public function from instrumentation.
pub fn observe_state<S: Discover, T>(
    state: &mut S,
    policy: &Policy<S>,
    run: impl FnOnce(&mut S) -> T,
) -> (T, Trace) {
    let readers = S::registry()
        .0
        .into_iter()
        .filter_map(|(method, callback)| match (callback, method.role) {
            (Callback::Read(read), Role::Reader | Role::ReadOnly) if policy.permits(&method) => {
                Some((method.name, read))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let before = unrecorded(|| crate::adaptive::snapshot(state, &readers));
    let (result, mut trace) = observe(|| run(state));
    unrecorded(|| {
        for ((channel, read), before) in readers.into_iter().zip(before) {
            let after = read(state);
            if before != after {
                trace.push(Event::Transition {
                    channel,
                    before,
                    after,
                });
            }
        }
    });
    (result, trace)
}

impl<S: Discover + Clone> AutoApi<S> {
    pub fn new(state: S, policy: Policy<S>) -> Result<Self, &'static str> {
        Self::with_adapter(state, policy, &Adapter::default())
    }

    pub fn with_adapter(
        state: S,
        policy: Policy<S>,
        previous: &Adapter,
    ) -> Result<Self, &'static str> {
        Self::build(state, policy, previous, None)
    }

    pub(crate) fn build(
        state: S,
        policy: Policy<S>,
        previous: &Adapter,
        observed: Option<&[crate::Hypothesis]>,
    ) -> Result<Self, &'static str> {
        let mut readers = Vec::new();
        let mut read_only = Vec::new();
        let mut writers = Vec::new();
        let mut methods = Vec::new();
        for (method, callback) in S::registry().0 {
            if !policy.permits(&method) {
                continue;
            }
            match (callback, method.role) {
                (Callback::Read(read), Role::Reader) if policy.writes => {
                    readers.push((method.name, read))
                }
                (Callback::Read(read), Role::Reader | Role::ReadOnly) => {
                    read_only.push((method.name, read))
                }
                (Callback::Write(write), Role::Writer)
                    if policy.writes
                        && observed
                            .is_none_or(|list| list.iter().any(|h| h.writer == method.name)) =>
                {
                    writers.push((method.name, write))
                }
                _ => continue,
            }
            methods.push(method);
        }
        let mut api = crate::adaptive::isolated(|| {
            Self::calibrate(
                state,
                readers,
                writers,
                read_only,
                Scope {
                    methods,
                    revision: policy.version,
                    guards: policy.guards,
                },
                previous,
                observed.unwrap_or_default(),
            )
        })??;
        api.effects = api.infer_effects()?;
        Ok(api)
    }
}
