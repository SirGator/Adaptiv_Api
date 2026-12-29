use std::sync::atomic::{AtomicI64, Ordering};
static LEVEL: AtomicI64 = AtomicI64::new(15);
fn brightness() -> i64 {
    LEVEL.load(Ordering::Relaxed)
}
fn dim(percent: i64) -> bool {
    if !(0..=100).contains(&percent) {
        return false;
    }
    LEVEL.store(percent, Ordering::Relaxed);
    true
}
fn main() -> std::io::Result<()> {
    autoapi::expose!(read[brightness], write[dim])?
        .serve(std::io::stdin().lock(), std::io::stdout().lock())
}
