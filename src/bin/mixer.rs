mod demo;
use autoapi::{Adapter, AutoApi, Policy};

#[derive(Clone, Default)]
struct Mixer {
    audio_volume_percent: i64,
    balance: i64,
    bass: i64,
    reverb_percent: i64,
}
#[autoapi::discover]
impl Mixer {
    pub fn volume(&self) -> i64 {
        self.audio_volume_percent
    }
    pub fn balance(&self) -> i64 {
        self.balance
    }
    #[autoapi(versions(2, 3, 4, 5, 6))]
    pub fn bass(&self) -> i64 {
        self.bass
    }
    #[autoapi(versions(1))]
    pub fn gain(&mut self, x: i64) -> bool {
        if !(0..=50).contains(&x) {
            return false;
        }
        self.audio_volume_percent = x * 2;
        true
    }
    #[autoapi(versions(1))]
    pub fn pan(&mut self, x: i64) -> bool {
        if !(0..=100).contains(&x) {
            return false;
        }
        self.balance = x - 50;
        true
    }
    #[autoapi(versions(2, 4, 5, 6))]
    pub fn level(&mut self, x: i64) -> bool {
        if !(0..=100).contains(&x) {
            return false;
        }
        self.audio_volume_percent = x;
        true
    }
    #[autoapi(versions(2, 3, 4, 5, 6))]
    pub fn stereo(&mut self, x: i64) -> bool {
        if !(-50..=50).contains(&x) {
            return false;
        }
        self.balance = -x;
        true
    }
    #[autoapi(versions(2, 3))]
    pub fn eq(&mut self, x: i64) -> bool {
        if !(0..=24).contains(&x) {
            return false;
        }
        self.bass = x - 12;
        true
    }
    #[autoapi(versions(4, 5, 6))]
    pub fn tone(&mut self, x: i64) -> bool {
        if !(0..=24).contains(&x) {
            return false;
        }
        self.bass = 12 - x;
        true
    }
    #[autoapi(versions(5, 6))]
    pub fn reverb(&self) -> i64 {
        self.reverb_percent
    }
    #[autoapi(versions(5))]
    pub fn room(&mut self, x: i64) -> bool {
        if !(0..=100).contains(&x) {
            return false;
        }
        self.reverb_percent = x;
        true
    }
    #[autoapi(versions(3))]
    pub fn faulty(&mut self, x: i64) -> bool {
        self.audio_volume_percent = x;
        self.balance = x;
        true
    }
}

fn build(state: Mixer, revision: u8, previous: &Adapter) -> demo::Build<Mixer> {
    AutoApi::with_adapter(state, Policy::isolated().revision(revision), previous)
}

fn main() -> std::io::Result<()> {
    demo::run(build)
}
