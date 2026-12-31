//! Discover Rust functions at compile time, observe calls and learn verified
//! channel mappings in isolated simulations. Use one [macro@discover] boundary
//! or [discover_file!] on an existing source file. Inventory is passive.
//!
//! ```
//! use autoapi::{AutoApi, Discover, Policy, Survey, Quantity, Unit};
//!
//! #[derive(Clone, Default)]
//! struct Station { temperature_celsius: i16, locked: bool }
//!
//! #[autoapi::discover]
//! impl Station {
//!     pub fn sample(&self) -> i16 { self.temperature_celsius }
//!     pub fn pulse(&mut self, step: u8) -> bool {
//!         self.temperature_celsius = 10 + 2 * i16::from(step);
//!         true
//!     }
//! }
//!
//! assert_eq!(Station::inventory().len(), 2);
//! let mut station = Station::default();
//! let policy = Policy::<Station>::isolated().guard(|_, old, new| old.locked == new.locked);
//! let mut survey = Survey::new(policy);
//! for input in 17..=21 {
//!     // These are normal operations chosen by the application.
//!     survey.observe(&mut station, |s| s.pulse(input));
//! }
//! assert_eq!(survey.hypotheses().len(), 1);
//! let mut api = survey.verify(station)?;
//! assert_eq!(api.describe()[0].meaning.resolved(), Some((Quantity::Temperature, Unit::Celsius)));
//! assert_eq!(api.effects()[0].writer, "pulse");
//! assert!(api.set("sample", 30));
//! assert!(!api.set("sample", 31));
//! let mut observer = AutoApi::new(api.state().clone(), Policy::read_only())?;
//! assert!(!observer.set("sample", 32));
//! # Ok::<(), &'static str>(())
//! ```
//!
//! [AutoApi::new] with [Policy::isolated] tests all eligible writers on
//! fresh copies. [Survey::verify] limits those tests to observed candidates.
//! Only choose this policy for pure getters, independent copies, safe trial
//! inputs and writers with no external effects. [Clone] alone does not ensure
//! isolation. A [Policy::guard] can protect additional private state.
//!
//! ## Manual registration
//!
//! Existing applications may also provide the methods explicitly. The current
//! host always controls permissions, even when reusing an older [Adapter].
//!
//! ```
//! use autoapi::adaptive_host;
//!
//! #[derive(Clone, Default)]
//! struct Device { level: i64, sensor: i64 }
//! impl Device {
//!     fn level(&self) -> i64 { self.level }
//!     fn sensor(&self) -> i64 { self.sensor }
//!     fn drive(&mut self, input: i64) -> bool {
//!         if !(0..=50).contains(&input) { return false; }
//!         self.level = 2 * input;
//!         true
//!     }
//! }
//!
//! let mut first = adaptive_host!(
//!     Device::default(), Device, read [level], write [drive], read_only [sensor]
//! )?;
//! assert!(first.set("level", 42));
//! assert!(!first.set("sensor", 42));
//! let checkpoint = first.adapter();
//! let next = adaptive_host!(
//!     first.state().clone(), Device, read [level], write [drive],
//!     read_only [sensor], previous = &checkpoint
//! )?;
//! assert_eq!(next.adaptation().learning_frames, 0);
//! assert_eq!(next.values(), [42]);
//! # Ok::<(), &'static str>(())
//! ```
//!
//! [AdaptiveHost] runs writes on clones. Never use callbacks with external
//! side effects or state that shares mutable data across clones.

extern crate self as autoapi;

mod adapter;
mod adaptive;
mod bridge;
mod client;
mod discovery;
mod evidence;
mod native;
mod observation;
mod semantics;
mod storage;
mod structured;
mod survey;

pub use adapter::{Adaptation, Adapter};
pub use adaptive::{AdaptiveHost, AutoApi, Reader, Route, Writer};
pub use autoapi_learning::*;
pub use autoapi_macros::{discover, discover_file};
pub use bridge::{Bridge, Proposal, Refusal, TransferReceipt};
pub use client::LocalClient;
pub use discovery::{Discover, Method, Parameter, Policy, Registry, Role, observe_state};
pub use native::{Function, Handler, Host, Reply, Request, Signature, serve_frames};
pub use observation::{Datum, Event, Phase, Trace, observe};
pub use semantics::{Basis, Channel, Effect, Meaning, Quantity, Unit};
pub use storage::AdapterStore;
pub use structured::{
    Field, FieldType, LengthUnit, StructuredCatalog, StructuredPreview, StructuredSource,
    StructuredTarget, preview_structured,
};
pub use survey::{Hypothesis, Survey};

#[doc(hidden)]
pub mod __private {
    pub use crate::{discovery::Callback, observation::invoke};
}

mod commands;
pub use commands::{CommandSpec, Shape};
