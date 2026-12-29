mod demo;
use autoapi::{Adapter, AutoApi, Policy};

#[derive(Clone)]
struct Greenhouse {
    temperature_celsius: i64,
    humidity_percent: i64,
    vent_percent: i64,
    motor_step: i64,
    shade_percent: i64,
}
impl Default for Greenhouse {
    fn default() -> Self {
        Self {
            temperature_celsius: 20,
            humidity_percent: 50,
            vent_percent: 0,
            motor_step: 10,
            shade_percent: 0,
        }
    }
}
#[autoapi::discover]
impl Greenhouse {
    pub fn temperature(&self) -> i64 {
        self.temperature_celsius
    }
    pub fn humidity(&self) -> i64 {
        self.humidity_percent
    }
    #[autoapi(versions(2, 3, 4, 5, 6))]
    pub fn vent(&self) -> i64 {
        self.vent_percent
    }
    #[autoapi(versions(1))]
    pub fn heat(&mut self, x: i64) -> bool {
        if !(0..=30).contains(&x) {
            return false;
        }
        self.temperature_celsius = 10 + x;
        true
    }
    #[autoapi(versions(1))]
    pub fn mist(&mut self, x: i64) -> bool {
        if !(0..=20).contains(&x) {
            return false;
        }
        self.humidity_percent = 5 * x;
        true
    }
    #[autoapi(versions(2, 3, 4, 5, 6))]
    pub fn thermostat(&mut self, x: i64) -> bool {
        if !(0..=30).contains(&x) {
            return false;
        }
        self.temperature_celsius = 40 - x;
        true
    }
    #[autoapi(versions(2, 3, 4, 5, 6))]
    pub fn spray(&mut self, x: i64) -> bool {
        if !(0..=100).contains(&x) {
            return false;
        }
        self.humidity_percent = x;
        true
    }
    #[autoapi(versions(2, 4, 5, 6))]
    pub fn motor(&mut self, x: i64) -> bool {
        if !(0..=100 / self.motor_step).contains(&x) {
            return false;
        }
        self.vent_percent = self.motor_step * x;
        true
    }
    #[autoapi(versions(5, 6))]
    pub fn shade(&self) -> i64 {
        self.shade_percent
    }
    #[autoapi(versions(5))]
    pub fn screen(&mut self, x: i64) -> bool {
        if !(0..=100).contains(&x) {
            return false;
        }
        self.shade_percent = 100 - x;
        true
    }
    #[autoapi(versions(3))]
    pub fn faulty(&mut self, x: i64) -> bool {
        self.vent_percent = x * x;
        true
    }
}

fn build(mut state: Greenhouse, revision: u8, previous: &Adapter) -> demo::Build<Greenhouse> {
    // The same motor gets a finer resolution with the new firmware.
    state.motor_step = if revision >= 4 { 2 } else { 10 };
    AutoApi::with_adapter(state, Policy::isolated().revision(revision), previous)
}

fn main() -> std::io::Result<()> {
    demo::run(build)
}
