mod demo;
use autoapi::{Adapter, adaptive_host};

#[derive(Clone, Default)]
struct Mixer {
    volume: i64,
    balance: i64,
    bass: i64,
    reverb: i64,
}
impl Mixer {
    fn volume(&self) -> i64 {
        self.volume
    }
    fn balance(&self) -> i64 {
        self.balance
    }
    fn bass(&self) -> i64 {
        self.bass
    }
    fn gain(&mut self, x: i64) -> bool {
        if !(0..=50).contains(&x) {
            return false;
        }
        self.volume = x * 2;
        true
    }
    fn pan(&mut self, x: i64) -> bool {
        if !(0..=100).contains(&x) {
            return false;
        }
        self.balance = x - 50;
        true
    }
    fn level(&mut self, x: i64) -> bool {
        if !(0..=100).contains(&x) {
            return false;
        }
        self.volume = x;
        true
    }
    fn stereo(&mut self, x: i64) -> bool {
        if !(-50..=50).contains(&x) {
            return false;
        }
        self.balance = -x;
        true
    }
    fn eq(&mut self, x: i64) -> bool {
        if !(0..=24).contains(&x) {
            return false;
        }
        self.bass = x - 12;
        true
    }
    fn tone(&mut self, x: i64) -> bool {
        if !(0..=24).contains(&x) {
            return false;
        }
        self.bass = 12 - x;
        true
    }
    fn reverb(&self) -> i64 {
        self.reverb
    }
    fn room(&mut self, x: i64) -> bool {
        if !(0..=100).contains(&x) {
            return false;
        }
        self.reverb = x;
        true
    }
    fn faulty(&mut self, x: i64) -> bool {
        self.volume = x;
        self.balance = x;
        true
    }
}

fn build(s: Mixer, v: u8, previous: &Adapter) -> demo::Build<Mixer> {
    match demo::FIXED.unwrap_or(v) {
        1 => Ok(Box::new(adaptive_host!(
            s, Mixer,
            read [volume, balance],
            write [pan, gain],
            previous = previous
        )?)),
        2 => Ok(Box::new(adaptive_host!(
            s, Mixer,
            read [bass, balance, volume],
            write [level, eq, stereo],
            previous = previous
        )?)),
        3 => Ok(Box::new(adaptive_host!(
            s, Mixer,
            read [bass, balance, volume],
            write [faulty, eq, stereo],
            previous = previous
        )?)),
        4 => Ok(Box::new(adaptive_host!(
            s, Mixer,
            read [volume, bass, balance],
            write [stereo, level, tone],
            previous = previous
        )?)),
        5 => Ok(Box::new(adaptive_host!(
            s, Mixer,
            read [reverb, balance, volume, bass],
            write [tone, room, stereo, level],
            previous = previous
        )?)),
        6 => Ok(Box::new(adaptive_host!(
            s, Mixer,
            read [volume, bass, balance],
            write [stereo, level, tone],
            read_only [reverb],
            previous = previous
        )?)),
        _ => Err("unknown version"),
    }
}

fn main() -> std::io::Result<()> {
    demo::run(build)
}
