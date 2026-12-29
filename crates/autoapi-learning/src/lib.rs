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

/// A complete frame describes all currently active sources and targets.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Experiment<const N: usize> {
    contacts: BTreeMap<(usize, usize), ContextContact>,
}

impl<const N: usize> Experiment<N> {
    /// Carry a verified contact into a fresh candidate without learning.
    /// The caller still has to verify the whole candidate and its contract.
    pub fn retain(
        &mut self,
        source: usize,
        target: usize,
        contact: ConsolidatedContact,
    ) -> Result<(), Rejection> {
        if source >= N || target >= N {
            return Err(Rejection::Missing);
        }
        if self
            .contacts
            .range((source, 0)..=(source, usize::MAX))
            .next()
            .is_some()
        {
            return Err(Rejection::Ambiguous);
        }
        self.contacts.insert((source, target), contact.0);
        Ok(())
    }

    pub fn observe(&mut self, sources: [bool; N], targets: [bool; N]) {
        for (i, present) in sources.into_iter().enumerate() {
            if !present {
                continue;
            }
            for (j, matched) in targets.into_iter().enumerate() {
                if matched || self.contacts.contains_key(&(i, j)) {
                    let gate = self.contacts.entry((i, j)).or_default();
                    gate.update(true, matched);
                    if *gate == ContextContact::Empty {
                        self.contacts.remove(&(i, j));
                    }
                }
            }
        }
    }

    pub fn contact_count(&self) -> usize {
        self.contacts.len()
    }

    /// Require a unique protected bijection and an independent host contract.
    pub fn verify(&self, allowed: impl Fn(usize, usize) -> bool) -> Result<Mapping<N>, Rejection> {
        if N == 0 {
            return Err(Rejection::Missing);
        }
        let mut routes = [0; N];
        let mut used = [false; N];
        for (i, target) in routes.iter_mut().enumerate() {
            let mut candidates = self.contacts.range((i, 0)..=(i, usize::MAX));
            let (&(_, j), gate) = candidates.next().ok_or(Rejection::Missing)?;
            if candidates.next().is_some() {
                return Err(Rejection::Ambiguous);
            }
            if *gate != ContextContact::Protected {
                return Err(Rejection::Unstable);
            }
            if used[j] {
                return Err(Rejection::Collision);
            }
            if !allowed(i, j) {
                return Err(Rejection::Contract);
            }
            used[j] = true;
            *target = j;
        }
        let gates = std::array::from_fn(|i| ConsolidatedContact(self.contacts[&(i, routes[i])]));
        Ok(Mapping { routes, gates })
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
