//! A verified adapter is independent of function pointers and registration order.
use crate::{ConsolidatedContact, Meaning, Method};
use serde::{Deserialize, Serialize};

/// A change in the contract can be invisible in the probe range. For
/// example, u8 and i16 both represent 1..=16. Always recheck the effects too.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BindingSchema {
    reader_signature: String,
    writer_signature: String,
    meaning: Meaning,
    writer_meaning: Meaning,
}

impl BindingSchema {
    pub(crate) fn from_methods(methods: &[Method], reader: &str, writer: &str) -> Option<Self> {
        let reader = methods.iter().find(|m| m.name == reader)?;
        let writer = methods.iter().find(|m| m.name == writer)?;
        Some(Self {
            reader_signature: reader.signature.to_owned(),
            writer_signature: writer.signature.to_owned(),
            meaning: reader.meaning(),
            writer_meaning: writer.meaning(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Link {
    pub reader: String,
    pub writer: String,
    pub slope: i128,
    pub offset: i128,
    pub contact: ConsolidatedContact,
    pub accepted_mask: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<BindingSchema>,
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
    /// Channels with no authorized and verified write path.
    pub read_only: Vec<String>,
    pub probe_calls: usize,
    pub learning_frames: usize,
}
