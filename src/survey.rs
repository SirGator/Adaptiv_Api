//! Learn candidates from ordinary calls. A survey has no dispatch capability.
//! Only a separate, host-authorized calibration can publish a write path.
use crate::{
    Adapter, AutoApi, ConsolidatedContact, Coupling, Datum, Discover, Event, Method, Policy, Role,
    Trace,
    evidence::{HOLDOUT, TRAINING, affine, predicts},
    observe_state,
};

/// A proposed effect, never a permission or a persisted adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hypothesis {
    pub writer: &'static str,
    pub channel: &'static str,
    pub slope: i128,
    pub offset: i128,
    pub(crate) contact: ConsolidatedContact,
}

struct Candidate {
    writer: &'static str,
    network: Coupling,
    target: Option<usize>,
    points: Vec<(i64, i64)>,
    disputed: bool,
}

impl Candidate {
    fn record(&mut self, target: usize, input: i64, output: i64) {
        if self.disputed {
            return;
        }
        let point = (input, output);
        if self.target.is_some_and(|j| j != target)
            || self.points.iter().any(|&(x, y)| x == input && y != output)
            || (self.points.len() >= 2
                && !affine(self.points[0], self.points[1])
                    .is_some_and(|(m, b)| predicts(m, b, input, output)))
        {
            self.disputed = true;
            return;
        }
        if self.points.len() == TRAINING + HOLDOUT || self.points.contains(&point) {
            return;
        }
        self.target = Some(target);
        if self.points.len() < TRAINING {
            self.network
                .observe_change(0, target)
                .expect("known reader");
        }
        self.points.push(point);
    }

    fn hypothesis(&self, readers: &[Method]) -> Option<Hypothesis> {
        if self.disputed || self.points.len() < TRAINING + HOLDOUT {
            return None;
        }
        let (slope, offset) = affine(self.points[0], self.points[1])?;
        let verified = self.network.verify(|_, j| self.target == Some(j)).ok()?;
        let edge = verified[0];
        Some(Hypothesis {
            writer: self.writer,
            channel: readers[edge.target].name,
            slope,
            offset,
            contact: edge.contact,
        })
    }
}

/// Observe a sequence of real host operations. The survey stores at most five
/// distinct input/output pairs per eligible writer, without retaining traces.
/// A new software revision should start its own survey.
pub struct Survey<S> {
    policy: Policy<S>,
    readers: Vec<Method>,
    candidates: Vec<Candidate>,
}

impl<S: Discover> Survey<S> {
    pub fn new(policy: Policy<S>) -> Self {
        let methods = S::inventory();
        let readers: Vec<_> = methods
            .iter()
            .copied()
            .filter(|m| matches!(m.role, Role::Reader | Role::ReadOnly) && policy.permits(m))
            .collect();
        let candidates = methods
            .iter()
            .filter(|m| m.role == Role::Writer && policy.permits(m))
            .map(|writer| Candidate {
                writer: writer.name,
                network: Coupling::new(1, readers.len()),
                target: None,
                points: Vec::new(),
                disputed: false,
            })
            .collect();
        Self {
            policy,
            readers,
            candidates,
        }
    }

    /// The caller performs the operation exactly once. Only pure, authorized
    /// readers are invoked by the observer.
    pub fn observe<T>(&mut self, state: &mut S, run: impl FnOnce(&mut S) -> T) -> (T, Trace) {
        let (result, trace) = observe_state(state, &self.policy, run);
        self.learn(&trace);
        (result, trace)
    }

    fn learn(&mut self, trace: &Trace) {
        if trace.dropped != 0 {
            return;
        }
        let mut writer = None;
        let mut changes = Vec::new();
        for event in &trace.events {
            match event {
                Event::Call {
                    owner,
                    method,
                    parent,
                    inputs,
                    output,
                    ..
                } => {
                    if *owner != std::any::type_name::<S>() || output.is_none() {
                        return;
                    }
                    if self.readers.iter().any(|r| r.name == *method) {
                        continue;
                    }
                    // Multiple writers, nested writes and unsupported calls
                    // cannot be assigned a unique effect.
                    let [Datum::Integer(input)] = inputs.as_slice() else {
                        return;
                    };
                    if writer.is_some() || parent.is_some() || *output != Some(Datum::Bool(true)) {
                        return;
                    }
                    writer = Some((*method, *input));
                }
                Event::Transition { channel, after, .. } => changes.push((*channel, *after)),
                Event::Change { .. } => return,
            }
        }
        let Some((name, input)) = writer else { return };
        let Some(candidate) = self.candidates.iter_mut().find(|c| c.writer == name) else {
            return;
        };
        if changes.is_empty() {
            return;
        }
        let [(channel, output)] = changes.as_slice() else {
            candidate.disputed = true;
            return;
        };
        let Some(j) = self
            .readers
            .iter()
            .position(|m| m.name == *channel && m.role == Role::Reader)
        else {
            candidate.disputed = true;
            return;
        };
        candidate.record(j, input, *output);
    }

    pub fn hypotheses(&self) -> Vec<Hypothesis> {
        self.candidates
            .iter()
            .filter_map(|c| c.hypothesis(&self.readers))
            .collect()
    }

    /// Check the proposed effects independently on isolated copies. With
    /// a read-only policy the resulting runtime only exposes readers.
    /// No writer outside the observed candidates is ever probed.
    pub fn verify(self, state: S) -> Result<AutoApi<S>, &'static str>
    where
        S: Clone,
    {
        let proposals = self.hypotheses();
        AutoApi::build(state, self.policy, &Adapter::default(), Some(&proposals))
    }
}
