//! Deterministic probing of isolated copies. Store only the changed coordinate
//! instead of retaining a full snapshot for every probe of every writer.
use crate::{Adaptation, Experiment, Reader, adapter::Link, adaptive::snapshot};

const TRAINING: usize = 3;
const HOLDOUT: usize = 2;

struct Sample {
    input: i64,
    change: Option<(usize, i64)>,
}

pub(crate) struct Evidence {
    accepted: Vec<Sample>,
    pub mask: u16,
}

impl Evidence {
    /// Bit x-1 records whether the current writer accepted input x. The mask
    /// is only a comparison signal; it is never used to authorize a write.
    pub fn collect<S: Clone, const N: usize>(
        state: &S,
        readers: &[Reader<S>; N],
        write: fn(&mut S, i64) -> bool,
        baseline: &[i64; N],
        preserves_read_only: impl Fn(&S) -> bool,
        report: &mut Adaptation,
    ) -> Result<Self, &'static str> {
        let mut accepted = Vec::with_capacity(u16::BITS as usize);
        let mut mask = 0u16;
        for bit in 0..u16::BITS {
            let input = i64::from(bit) + 1;
            let mut trial = state.clone();
            report.probe_calls += 1;
            if !write(&mut trial, input) {
                continue;
            }
            if !preserves_read_only(&trial) {
                return Err("writer changes a read-only channel");
            }
            mask |= 1 << bit;
            let mut changes = snapshot(&trial, readers)
                .into_iter()
                .enumerate()
                .filter(|&(j, value)| value != baseline[j]);
            let change = changes.next();
            if changes.next().is_some() {
                return Err("ambiguous or unverified mapping");
            }
            accepted.push(Sample { input, change });
        }
        let evidence = Self { accepted, mask };
        if evidence.changes().count() < TRAINING + HOLDOUT {
            return Err("insufficient evidence");
        }
        Ok(evidence)
    }

    fn changes(&self) -> impl Iterator<Item = (usize, i64, i64)> + '_ {
        self.accepted.iter().filter_map(|s| {
            let (j, value) = s.change?;
            Some((j, s.input, value))
        })
    }

    pub fn train<const N: usize>(
        &self,
        network: &mut Experiment<N>,
        source: usize,
        report: &mut Adaptation,
    ) {
        for (target, _, _) in self.changes().take(TRAINING) {
            network.observe(
                std::array::from_fn(|k| k == source),
                std::array::from_fn(|k| k == target),
            );
            report.learning_frames += 1;
        }
    }

    pub fn verifies(&self, target: usize) -> bool {
        self.changes().skip(TRAINING).all(|(j, _, _)| j == target)
    }

    fn matches(&self, target: usize, baseline: i64, slope: i128, offset: i128) -> bool {
        self.accepted.iter().all(|sample| {
            let actual = match sample.change {
                Some((j, value)) if j == target => value,
                Some(_) => return false,
                // A reported success with no change is valid only if the
                // predicted output already equalled the original reading.
                None => baseline,
            };
            slope
                .checked_mul(sample.input.into())
                .and_then(|y| y.checked_add(offset))
                == Some(i128::from(actual))
        })
    }

    pub fn agrees_with(&self, old: &Link, target: usize, baseline: i64) -> bool {
        self.mask == old.accepted_mask && self.matches(target, baseline, old.slope, old.offset)
    }

    pub fn fit(&self, target: usize, baseline: i64) -> Result<(i128, i128), &'static str> {
        let mut changes = self.changes();
        let (_, x0, y0) = changes.next().ok_or("missing first observation")?;
        let (_, x1, y1) = changes.next().ok_or("missing second observation")?;
        let slope = (i128::from(y1) - i128::from(y0)) / i128::from(x1 - x0);
        let offset = i128::from(y0) - slope * i128::from(x0);
        if slope == 0 || !self.matches(target, baseline, slope, offset) {
            return Err("inconsistent transformation");
        }
        Ok((slope, offset))
    }
}
