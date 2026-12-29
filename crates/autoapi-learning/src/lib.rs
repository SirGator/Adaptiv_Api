//! Experimental binary channel coupling. No host calls.
use nerva::learning::ContextContact;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One verified gate. Endpoints are resolved against the new registry on import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ContextContact")]
pub struct ConsolidatedContact(ContextContact);

impl TryFrom<ContextContact> for ConsolidatedContact {
    type Error = &'static str;

    fn try_from(gate: ContextContact) -> Result<Self, Self::Error> {
        match gate {
            ContextContact::Protected => Ok(Self(gate)),
            _ => Err("contact is not consolidated"),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Rejection {
    Missing,
    Ambiguous,
    Unstable,
    Collision,
    Contract,
}

/// A verified edge in a dynamically sized set of contacts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Connection {
    pub target: usize,
    pub contact: ConsolidatedContact,
}

/// Sparse NERVA contacts for a discovered registry. Writers must each have
/// one unique target. Extra readers may be independent, read-only sensors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Coupling {
    sources: usize,
    targets: usize,
    contacts: BTreeMap<(usize, usize), ContextContact>,
}

impl Coupling {
    pub fn new(sources: usize, targets: usize) -> Self {
        Self {
            sources,
            targets,
            contacts: BTreeMap::new(),
        }
    }

    fn contacts_for(
        &self,
        source: usize,
    ) -> impl Iterator<Item = (&(usize, usize), &ContextContact)> {
        self.contacts.range((source, 0)..=(source, usize::MAX))
    }

    /// The caller still has to verify the whole candidate and its contract.
    pub fn retain(
        &mut self,
        source: usize,
        target: usize,
        contact: ConsolidatedContact,
    ) -> Result<(), Rejection> {
        if source >= self.sources || target >= self.targets {
            return Err(Rejection::Missing);
        }
        if self.contacts_for(source).next().is_some() {
            return Err(Rejection::Ambiguous);
        }
        self.contacts.insert((source, target), contact.0);
        Ok(())
    }

    fn observe_source(&mut self, source: usize, active: impl Fn(usize) -> bool) {
        for j in 0..self.targets {
            let matched = active(j);
            if matched || self.contacts.contains_key(&(source, j)) {
                let gate = self.contacts.entry((source, j)).or_default();
                gate.update(true, matched);
                if *gate == ContextContact::Empty {
                    self.contacts.remove(&(source, j));
                }
            }
        }
    }

    pub fn observe_change(&mut self, source: usize, target: usize) -> Result<(), Rejection> {
        if source >= self.sources || target >= self.targets {
            return Err(Rejection::Missing);
        }
        self.observe_source(source, |j| j == target);
        Ok(())
    }

    pub fn verify(
        &self,
        allowed: impl Fn(usize, usize) -> bool,
    ) -> Result<Vec<Connection>, Rejection> {
        if self.sources == 0 {
            return Err(Rejection::Missing);
        }
        let mut routes = Vec::new();
        let mut used = std::collections::BTreeSet::new();
        for i in 0..self.sources {
            let mut candidates = self.contacts_for(i);
            let (&(_, j), gate) = candidates.next().ok_or(Rejection::Missing)?;
            if candidates.next().is_some() {
                return Err(Rejection::Ambiguous);
            }
            let contact = ConsolidatedContact::try_from(*gate).map_err(|_| Rejection::Unstable)?;
            if !used.insert(j) {
                return Err(Rejection::Collision);
            }
            if !allowed(i, j) {
                return Err(Rejection::Contract);
            }
            routes.push(Connection { target: j, contact });
        }
        Ok(routes)
    }
}

/// A complete frame describes all currently active sources and targets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Experiment<const N: usize>(Coupling);

impl<const N: usize> Default for Experiment<N> {
    fn default() -> Self {
        Self(Coupling::new(N, N))
    }
}

impl<const N: usize> Experiment<N> {
    pub fn retain(
        &mut self,
        source: usize,
        target: usize,
        contact: ConsolidatedContact,
    ) -> Result<(), Rejection> {
        self.0.retain(source, target, contact)
    }

    pub fn observe(&mut self, sources: [bool; N], targets: [bool; N]) {
        for (i, present) in sources.into_iter().enumerate() {
            if present {
                self.0.observe_source(i, |j| targets[j]);
            }
        }
    }

    pub fn contact_count(&self) -> usize {
        self.0.contacts.len()
    }

    /// Require a unique protected bijection and an independent host contract.
    pub fn verify(&self, allowed: impl Fn(usize, usize) -> bool) -> Result<Mapping<N>, Rejection> {
        let edges = self.0.verify(allowed)?;
        Ok(Mapping {
            routes: std::array::from_fn(|i| edges[i].target),
            gates: std::array::from_fn(|i| edges[i].contact),
        })
    }
}

/// Immutable snapshot, independent of subsequent evidence.
#[derive(Debug, PartialEq, Eq)]
pub struct Mapping<const N: usize> {
    routes: [usize; N],
    gates: [ConsolidatedContact; N],
}
impl<const N: usize> Mapping<N> {
    pub fn target(&self, source: usize) -> Option<usize> {
        self.routes.get(source).copied()
    }

    pub fn contact(&self, source: usize) -> Option<ConsolidatedContact> {
        self.gates.get(source).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejection() {
        let mut e = Experiment::default();
        let check = |_: usize, _: usize| true;
        assert_eq!(e.verify(check), Err(Rejection::Missing));
        e.observe([true, false], [true, false]);
        assert_eq!(e.verify(check), Err(Rejection::Unstable));
        for _ in 0..3 {
            e.observe([true, true], [true, true]);
        }
        assert_eq!(e.verify(check), Err(Rejection::Ambiguous));
        for _ in 0..3 {
            e.observe([true, true], [true, false]);
        }
        assert_eq!(e.verify(check), Err(Rejection::Collision));
        assert_eq!(e.verify(|_, _| false), Err(Rejection::Contract));
    }
    #[test]
    fn permutations() {
        for p in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ] {
            let mut e = Experiment::<3>::default();
            for round in 1..=3 {
                for (i, &j) in p.iter().enumerate() {
                    e.observe(
                        std::array::from_fn(|k| k == i),
                        std::array::from_fn(|k| k == j),
                    );
                }
                let result = e.verify(|_, _| true);
                if round < 3 {
                    assert_eq!(result, Err(Rejection::Unstable))
                } else {
                    assert_eq!(result.unwrap().routes, p)
                }
            }
        }
    }

    #[test]
    fn retained_contacts_still_require_a_complete_verified_bijection() {
        let mut original = Experiment::<1>::default();
        for _ in 0..3 {
            original.observe([true], [true]);
        }
        let gate = original.verify(|_, _| true).unwrap().contact(0).unwrap();
        let mut next = Experiment::<2>::default();
        assert_eq!(next.retain(1, 2, gate), Err(Rejection::Missing));
        next.retain(1, 0, gate).unwrap();
        assert_eq!(next.retain(1, 1, gate), Err(Rejection::Ambiguous));
        assert_eq!(next.verify(|_, _| true), Err(Rejection::Missing));
        for _ in 0..3 {
            next.observe([true, false], [false, true]);
        }
        assert_eq!(next.verify(|i, _| i == 0), Err(Rejection::Contract));
        assert_eq!(next.verify(|_, _| true).unwrap().routes, [1, 0]);
    }
}
