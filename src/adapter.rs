//! A verified adapter is independent of function pointers and registration order.
use crate::ConsolidatedContact;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Link {
    pub reader: String,
    pub writer: String,
    pub slope: i128,
    pub offset: i128,
    pub contact: ConsolidatedContact,
    pub accepted_mask: u16,
}

/// A candidate for the next calibration. It never grants access to a callback.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Adapter {
    pub(crate) links: Vec<Link>,
    pub(crate) read_only: Vec<String>,
}

/// Work actually performed during the most recent successful calibration.
/// Names refer to public channels, not internal host methods.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Adaptation {
    pub reused: Vec<String>,
    pub retrained: Vec<String>,
    pub added: Vec<String>,
    /// Write paths that disappeared, including downgrades to read-only.
    pub removed: Vec<String>,
    /// Current host-declared read-only channels, outside the learning network.
    pub read_only: Vec<String>,
    pub probe_calls: usize,
    pub learning_frames: usize,
}
