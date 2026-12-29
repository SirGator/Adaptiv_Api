mod demo;
use autoapi::{Adapter, adaptive_host};

#[derive(Clone)]
struct Greenhouse {
    temperature: i64,
    humidity: i64,
    vent: i64,
    motor_step: i64,
    shade: i64,
}
impl Default for Greenhouse {
    fn default() -> Self {
        Self {
            temperature: 20,
            humidity: 50,
            vent: 0,
            motor_step: 10,
            shade: 0,
        }
    }
}
impl Greenhouse {
    fn temperature(&self) -> i64 {
        self.temperature
    }
    fn humidity(&self) -> i64 {
        self.humidity
    }
    fn vent(&self) -> i64 {
        self.vent
    }
    fn heat(&mut self, x: i64) -> bool {
        if !(0..=30).contains(&x) {
            return false;
        }
        self.temperature = 10 + x;
        true
    }
    fn mist(&mut self, x: i64) -> bool {
        if !(0..=20).contains(&x) {
            return false;
        }
        self.humidity = 5 * x;
        true
    }
    fn thermostat(&mut self, x: i64) -> bool {
        if !(0..=30).contains(&x) {
            return false;
        }
        self.temperature = 40 - x;
        true
    }
    fn spray(&mut self, x: i64) -> bool {
        if !(0..=100).contains(&x) {
            return false;
        }
        self.humidity = x;
        true
    }
    fn motor(&mut self, x: i64) -> bool {
        if !(0..=100 / self.motor_step).contains(&x) {
            return false;
        }
        self.vent = self.motor_step * x;
        true
    }
    fn shade(&self) -> i64 {
        self.shade
    }
    fn screen(&mut self, x: i64) -> bool {
        if !(0..=100).contains(&x) {
            return false;
        }
        self.shade = 100 - x;
        true
    }
    fn faulty(&mut self, x: i64) -> bool {
        self.vent = x * x;
        true
    }
}

fn build(mut s: Greenhouse, v: u8, previous: &Adapter) -> demo::Build<Greenhouse> {
    // The method name stays the same when the actuator resolution changes.
    s.motor_step = if v >= 4 { 2 } else { 10 };
    match demo::FIXED.unwrap_or(v) {
        1 => Ok(Box::new(adaptive_host!(
            s, Greenhouse,
            read [temperature, humidity],
            write [heat, mist],
            previous = previous
        )?)),
        2 => Ok(Box::new(adaptive_host!(
            s, Greenhouse,
            read [humidity, vent, temperature],
            write [motor, thermostat, spray],
            previous = previous
        )?)),
        3 => Ok(Box::new(adaptive_host!(
            s, Greenhouse,
            read [humidity, vent, temperature],
            write [faulty, thermostat, spray],
            previous = previous
        )?)),
        4 => Ok(Box::new(adaptive_host!(
            s, Greenhouse,
            read [temperature, humidity, vent],
            write [spray, motor, thermostat],
            previous = previous
        )?)),
        5 => Ok(Box::new(adaptive_host!(
            s, Greenhouse,
            read [vent, shade, temperature, humidity],
            write [thermostat, screen, spray, motor],
            previous = previous
        )?)),
        6 => Ok(Box::new(adaptive_host!(
            s, Greenhouse,
            read [temperature, humidity, vent],
            write [spray, motor, thermostat],
            read_only [shade],
            previous = previous
        )?)),
        _ => Err("unknown version"),
    }
}

fn main() -> std::io::Result<()> {
    demo::run(build)
}
