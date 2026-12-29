use autoapi::adaptive_host;

#[derive(Clone, Default)]
struct Panel {
    fan: i64,
    light: i64,
}
impl Panel {
    fn rpm(&self) -> i64 {
        self.fan * 100 + 500
    }
    fn brightness(&self) -> i64 {
        self.light * 2
    }
    fn alpha(&mut self, x: i64) -> bool {
        if !(0..=50).contains(&x) {
            return false;
        }
        self.light = x;
        true
    }
    fn beta(&mut self, x: i64) -> bool {
        if !(0..=30).contains(&x) {
            return false;
        }
        self.fan = x;
        true
    }
}
fn main() -> std::io::Result<()> {
    let mut host =
        adaptive_host!(Panel::default(), Panel, read [rpm,brightness], write [alpha,beta])
            .map_err(std::io::Error::other)?;
    for name in ["rpm", "brightness"] {
        let route = host.route(name).unwrap();
        eprintln!(
            "{} -> {name} = {} * x + {}",
            route.writer, route.slope, route.offset
        );
    }
    host.serve(std::io::stdin().lock(), std::io::stdout().lock())
}
