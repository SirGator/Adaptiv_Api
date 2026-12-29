//! An independent read-only simulation. The clock and update controls belong
//! to this fixture, outside the functions published by AutoAPI.
use autoapi::{AutoApi, Policy, Reply, Request, serve_frames};
use serde::Deserialize;
use std::{cell::Cell, io};

#[derive(Clone, Default)]
struct Sensor {
    tick: Cell<u8>,
}

#[autoapi::discover]
impl Sensor {
    #[autoapi(versions(1, 3))]
    pub fn read_temperature_fahrenheit(&self) -> i16 {
        50 + 9 * i16::from(self.tick.get())
    }

    #[autoapi(versions(1))]
    pub fn relative_humidity_percent(&self) -> u8 {
        35 + 5 * self.tick.get()
    }

    // V2 changes the names, units and Rust types. V3 publishes both
    // temperature channels, so the receiving program must not choose one.
    #[autoapi(versions(2, 3))]
    pub fn get_temperature_celsius(&self) -> u8 {
        10 + 5 * self.tick.get()
    }

    #[autoapi(versions(2, 3))]
    pub fn humidity_permille(&self) -> u16 {
        350 + 50 * u16::from(self.tick.get())
    }

    // Intentionally the same physical percentages as humidity.
    pub fn brightness_percent(&self) -> u8 {
        35 + 5 * self.tick.get()
    }

    pub fn sample_number(&self) -> u8 {
        self.tick.get()
    }

    fn advance(&self) {
        self.tick.set((self.tick.get() + 1) % 7);
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Command {
    Api(Request),
    Control(Control),
    Version(Update),
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Control {
    Advance {},
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    update: u8,
}

fn build(state: Sensor, version: u8) -> Result<AutoApi<Sensor>, &'static str> {
    if !(1..=3).contains(&version) {
        return Err("unknown version");
    }
    AutoApi::new(state, Policy::read_only().revision(version))
}

fn main() -> io::Result<()> {
    let mut api = build(Sensor::default(), 1).map_err(io::Error::other)?;
    serve_frames(
        io::stdin().lock(),
        io::stdout().lock(),
        |request| match request {
            Command::Api(req) => api.handle(req),
            Command::Control(Control::Advance {}) => {
                api.state().advance();
                Reply::Accepted(true)
            }
            Command::Version(Update { update }) => match build(api.state().clone(), update) {
                Ok(next) => {
                    api = next;
                    Reply::Accepted(true)
                }
                Err(reason) => Reply::Error(reason.into()),
            },
        },
    )
}
