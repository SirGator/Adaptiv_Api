use autoapi::{AutoApi, Policy};

#[derive(Clone, Default)]
struct Panel {
    fan: i64,
    light: i64,
}
#[autoapi::discover]
impl Panel {
    pub fn rpm(&self) -> i64 {
        self.fan * 100 + 500
    }
    pub fn brightness(&self) -> i64 {
        self.light * 2
    }
    pub fn alpha(&mut self, x: i64) -> bool {
        if !(0..=50).contains(&x) {
            return false;
        }
        self.light = x;
        true
    }
    pub fn beta(&mut self, x: i64) -> bool {
        if !(0..=30).contains(&x) {
            return false;
        }
        self.fan = x;
        true
    }
}
fn main() -> std::io::Result<()> {
    let mut host =
        AutoApi::new(Panel::default(), Policy::isolated()).map_err(std::io::Error::other)?;
    host.serve(std::io::stdin().lock(), std::io::stdout().lock())
}
