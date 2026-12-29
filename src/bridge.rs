//! Pair compatible quantities between two independently discovered local
//! programs. No declaration or numeric range by itself enables dispatch.
use crate::{Channel, Coupling, LocalClient, Reply, Request, Unit};
use std::{collections::BTreeSet, io};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    UnknownMeaningOrUnit,
    MissingTarget,
    Ambiguous,
    ReadOnly,
}

/// The source sample and the value read back after delivery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransferReceipt {
    pub input: i64,
    pub value: i64,
}

#[derive(Debug)]
pub struct Proposal {
    pub source: Channel,
    pub target: Channel,
    target_index: usize,
    units: (Unit, Unit),
    inputs: BTreeSet<i64>,
}

impl Proposal {
    pub fn confirmations(&self) -> usize {
        self.inputs.len()
    }

    fn sample(&self, source: &mut LocalClient) -> io::Result<(i64, i64)> {
        let input = source.read(&self.source.name)?;
        if !self.source.represents(input) {
            return Err(io::Error::other("reading outside declared source type"));
        }
        let value = self
            .units
            .0
            .convert(input, self.units.1)
            .filter(|value| self.target.represents(*value))
            .ok_or_else(|| io::Error::other("no exact conversion"))?;
        Ok((input, value))
    }
}

/// A session starts with proposals only. Five distinct, observable effects
/// per channel are required, three for NERVA and two for verification.
pub struct Bridge {
    sources: Vec<Channel>,
    targets: Vec<Channel>,
    proposals: Vec<Proposal>,
    refused: Vec<(String, Refusal)>,
    network: Coupling,
    verified: Vec<crate::Connection>,
    sessions: Option<(u64, u64)>,
}

fn unique(channels: &[Channel]) -> io::Result<()> {
    if channels.iter().any(|c| !c.represents(0)) {
        return Err(io::Error::other("unsupported channel type"));
    }
    let mut names = BTreeSet::new();
    if channels
        .iter()
        .any(|c| c.name.is_empty() || !names.insert(&c.name))
    {
        return Err(io::Error::other("duplicate or empty channel name"));
    }
    Ok(())
}

impl Bridge {
    pub fn discover(source: &mut LocalClient, target: &mut LocalClient) -> io::Result<Self> {
        Self::plan(source.describe()?, target.describe()?)
    }

    pub fn plan(sources: Vec<Channel>, targets: Vec<Channel>) -> io::Result<Self> {
        unique(&sources)?;
        unique(&targets)?;
        let mut proposals = Vec::new();
        let mut refused = Vec::new();
        for src in &sources {
            let Some((q, from)) = src.meaning.resolved() else {
                refused.push((src.name.clone(), Refusal::UnknownMeaningOrUnit));
                continue;
            };
            let mut candidates = targets
                .iter()
                .enumerate()
                .filter(|(_, c)| c.meaning.quantity == Some(q));
            let Some((index, dest)) = candidates.next() else {
                refused.push((src.name.clone(), Refusal::MissingTarget));
                continue;
            };
            if candidates.next().is_some()
                || sources
                    .iter()
                    .filter(|c| c.meaning.quantity == Some(q))
                    .count()
                    != 1
            {
                refused.push((src.name.clone(), Refusal::Ambiguous));
                continue;
            }
            let Some((_, to)) = dest.meaning.resolved() else {
                refused.push((src.name.clone(), Refusal::UnknownMeaningOrUnit));
                continue;
            };
            if !dest.writable {
                refused.push((src.name.clone(), Refusal::ReadOnly));
                continue;
            }
            proposals.push(Proposal {
                source: src.clone(),
                target: dest.clone(),
                target_index: index,
                units: (from, to),
                inputs: BTreeSet::new(),
            });
        }
        let network = Coupling::new(proposals.len(), targets.len());
        Ok(Self {
            sources,
            targets,
            network,
            proposals,
            refused,
            verified: Vec::new(),
            sessions: None,
        })
    }

    pub fn proposals(&self) -> &[Proposal] {
        &self.proposals
    }
    pub fn refused(&self) -> &[(String, Refusal)] {
        &self.refused
    }
    pub fn ready(&self) -> bool {
        !self.verified.is_empty()
    }

    fn reset(&mut self) {
        self.verified.clear();
        self.network = Coupling::new(self.proposals.len(), self.targets.len());
        for p in &mut self.proposals {
            p.inputs.clear();
        }
    }

    fn refresh(&mut self, source: &mut LocalClient, target: &mut LocalClient) -> io::Result<()> {
        let sessions = (source.session, target.session);
        if self.sessions.is_some_and(|s| s != sessions) {
            self.reset();
        }
        let incoming = source.describe()?;
        let outgoing = target.describe()?;
        if self.sources != incoming || self.targets != outgoing {
            self.reset();
            *self = Self::plan(incoming, outgoing)?;
        }
        self.sessions = Some(sessions);
        Ok(())
    }

    /// Inspect one real source reading per proposal. All target calls in
    /// this phase are previews. Repeating the same observation adds no evidence.
    pub fn observe(
        &mut self,
        source: &mut LocalClient,
        target: &mut LocalClient,
    ) -> io::Result<bool> {
        let result = self.observe_once(source, target);
        if result.is_err() {
            self.reset();
        }
        result
    }

    fn observe_once(
        &mut self,
        source: &mut LocalClient,
        target: &mut LocalClient,
    ) -> io::Result<bool> {
        self.refresh(source, target)?;
        if self.ready() || self.proposals.is_empty() {
            return Ok(self.ready());
        }
        for (i, p) in self.proposals.iter_mut().enumerate() {
            if p.inputs.len() >= 5 {
                continue;
            }
            let (input, value) = p.sample(source)?;
            if p.inputs.contains(&input) {
                continue;
            }
            let response = target.request(Request::Preview {
                channel: p.target.clone(),
                value,
            })?;
            let Reply::Effect {
                name,
                before,
                after,
            } = response
            else {
                return Err(io::Error::other("target rejected preview"));
            };
            let observed = self
                .targets
                .iter()
                .position(|t| t.name == name)
                .ok_or_else(|| io::Error::other("unrecognized effect"))?;
            if observed != p.target_index || after != value || !p.target.represents(before) {
                return Err(io::Error::other("unexpected target effect"));
            }
            if before == after {
                continue;
            }
            if p.inputs.len() < 3 {
                self.network
                    .observe_change(i, observed)
                    .map_err(|_| io::Error::other("invalid observation"))?;
            }
            p.inputs.insert(input);
        }
        if self.proposals.iter().all(|p| p.inputs.len() >= 5) {
            self.verified = self
                .network
                .verify(|i, j| self.proposals[i].target_index == j)
                .map_err(|_| io::Error::other("unverified coupling"))?;
        }
        Ok(self.ready())
    }

    /// Commit exactly one approved coupling. Changed descriptions discard the
    /// session's evidence before any write. The target checks its own contract.
    pub fn transfer(
        &mut self,
        source: &mut LocalClient,
        target: &mut LocalClient,
        name: &str,
    ) -> io::Result<i64> {
        Ok(self.transfer_with_receipt(source, target, name)?.value)
    }

    /// Sample once and verify delivery with a separate read. An error after
    /// dispatch revokes approval but cannot undo a write already applied.
    pub fn transfer_with_receipt(
        &mut self,
        source: &mut LocalClient,
        target: &mut LocalClient,
        name: &str,
    ) -> io::Result<TransferReceipt> {
        self.refresh(source, target).inspect_err(|_| self.reset())?;
        if !self.ready() {
            return Err(io::Error::other("coupling is not verified"));
        }
        let index = self
            .proposals
            .iter()
            .position(|p| p.source.name == name)
            .ok_or_else(|| io::Error::other("no such coupling"))?;
        self.deliver(source, target, index)
            .inspect_err(|_| self.reset())
    }

    fn deliver(
        &self,
        source: &mut LocalClient,
        target: &mut LocalClient,
        index: usize,
    ) -> io::Result<TransferReceipt> {
        let p = &self.proposals[index];
        let (input, value) = p.sample(source)?;
        let reply = target.request(Request::Deliver {
            channel: self.targets[self.verified[index].target].clone(),
            value,
        })?;
        if !matches!(reply, Reply::Effect { name, after, .. } if name == p.target.name && after == value)
        {
            return Err(io::Error::other("transfer rejected"));
        }
        if target.read(&p.target.name)? != value {
            return Err(io::Error::other("readback mismatch"));
        }
        Ok(TransferReceipt { input, value })
    }
}
