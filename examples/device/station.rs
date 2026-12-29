//! A small existing application module.
pub fn get_temperature() -> f64 {
    21.5
}

#[derive(Clone, Default)]
pub struct Station {
    temperature_celsius: i16,
}

impl Station {
    pub fn sample(&self) -> i16 {
        self.temperature_celsius
    }
    pub fn status(&self) -> u8 {
        1
    }
    pub fn pulse(&mut self, step: u8) -> bool {
        if step > 30 {
            return false;
        }
        self.temperature_celsius = 10 + 2 * i16::from(step);
        self.sample() >= 10
    }
}
