use std::sync::Mutex;
static COUNT: Mutex<i64> = Mutex::new(0);
fn current_count() -> i64 {
    *COUNT.lock().unwrap()
}
fn reset_to(number: i64) -> bool {
    *COUNT.lock().unwrap() = number;
    true
}
fn main() -> std::io::Result<()> {
    autoapi::expose!(read[current_count], write[reset_to])?
        .serve(std::io::stdin().lock(), std::io::stdout().lock())
}
