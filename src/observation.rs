//! Opt-in, bounded tracing on the calling thread. No global collection,
//! network publication or persistence of argument and result values.
use serde::Serialize;
use std::cell::RefCell;

const LIMIT: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Datum {
    Integer(i64),
    Bool(bool),
    Float(f64),
    Unit,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Probe,
    Commit,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// IDs and parent IDs are indices into this recording. A missing output
    /// means the call did not return normally.
    Call {
        id: usize,
        parent: Option<usize>,
        owner: &'static str,
        method: &'static str,
        inputs: Vec<Datum>,
        output: Option<Datum>,
    },
    Change {
        phase: Phase,
        writer: &'static str,
        input: i64,
        channel: &'static str,
        before: i64,
        after: i64,
    },
    /// Net change across a host operation. There may be multiple calls, so
    /// this event does not attribute the change to an individual writer.
    Transition {
        channel: &'static str,
        before: i64,
        after: i64,
    },
}

#[derive(Default, Debug, Serialize)]
pub struct Trace {
    pub events: Vec<Event>,
    pub dropped: usize,
}

#[derive(Default)]
struct Recording {
    trace: Trace,
    parent: Option<usize>,
}

impl Trace {
    pub(crate) fn push(&mut self, event: Event) -> Option<usize> {
        let index = self.events.len();
        if index >= LIMIT {
            self.dropped += 1;
            return None;
        }
        self.events.push(event);
        Some(index)
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Recording>> = const { RefCell::new(None) };
}

struct Scope(Option<Recording>);
impl Drop for Scope {
    fn drop(&mut self) {
        CURRENT.replace(self.0.take());
    }
}

/// Snapshot reads should not appear as calls made by the host.
pub(crate) fn unrecorded<T>(run: impl FnOnce() -> T) -> T {
    let _scope = Scope(CURRENT.take());
    run()
}

/// Record instrumented calls on this thread during `run`. A nested scope
/// receives its own recording. Only the first 4096 events are retained.
pub fn observe<T>(run: impl FnOnce() -> T) -> (T, Trace) {
    let _scope = Scope(CURRENT.replace(Some(Recording::default())));
    let result = run();
    let recording = CURRENT.take().expect("active observation scope");
    (result, recording.trace)
}

struct Call {
    id: usize,
    parent: Option<usize>,
}

impl Drop for Call {
    fn drop(&mut self) {
        CURRENT.with_borrow_mut(|current| {
            if let Some(recording) = current {
                recording.parent = self.parent;
            }
        });
    }
}

#[doc(hidden)]
pub fn invoke<T: Copy>(
    owner: &'static str,
    method: &'static str,
    inputs: &[Datum],
    function: impl FnOnce() -> T,
    outcome: impl FnOnce(T) -> Datum,
) -> T {
    let call = CURRENT.with_borrow_mut(|current| {
        let recording = current.as_mut()?;
        let parent = recording.parent;
        let id = recording.trace.push(Event::Call {
            id: recording.trace.events.len(),
            parent,
            owner,
            method,
            inputs: inputs.to_vec(),
            output: None,
        })?;
        recording.parent = Some(id);
        Some(Call { id, parent })
    });
    let result = function();
    if let Some(call) = call {
        let value = outcome(result);
        CURRENT.with_borrow_mut(|current| {
            if let Some(recording) = current
                && let Event::Call { output, .. } = &mut recording.trace.events[call.id]
            {
                *output = Some(value);
            }
        });
    }
    result
}

pub(crate) fn change(
    phase: Phase,
    writer: &'static str,
    input: i64,
    channel: &'static str,
    before: i64,
    after: i64,
) {
    if before != after {
        CURRENT.with_borrow_mut(|current| {
            if let Some(recording) = current {
                recording.trace.push(Event::Change {
                    phase,
                    writer,
                    input,
                    channel,
                    before,
                    after,
                });
            }
        });
    }
}
