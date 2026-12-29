//! Native registration and local channel coupling for isolated Rust simulations.
//!
//! The host supplies methods, without specifying the reader/writer pairing.
//! Names used in the public API come from the readers. The current registry
//! is always authoritative, even when reusing an older [Adapter].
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

mod adapter;
mod adaptive;
mod client;
mod evidence;
mod native;
mod storage;

pub use adapter::{Adaptation, Adapter};
pub use adaptive::{AdaptiveHost, Reader, Route, Writer};
pub use autoapi_learning::*;
pub use client::LocalClient;
pub use native::{Function, Handler, Host, Reply, Request, Signature, serve_frames};
pub use storage::AdapterStore;
