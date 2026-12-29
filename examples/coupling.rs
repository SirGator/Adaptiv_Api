use autoapi::{Experiment, Rejection};
fn main() {
    let mut trial = Experiment::<2>::default();
    let a = [true, false];
    let b = [false, true];
    for _ in 0..3 {
        trial.observe(a, b);
        trial.observe(b, a);
    }
    let stable = trial.verify(|i, j| i != j).unwrap();
    println!("Initial {stable:?}");
    trial.observe(a, a);
    assert_eq!(trial.verify(|_, _| true), Err(Rejection::Ambiguous));
    assert_eq!(stable.target(0), Some(1));
    println!("Störung blockiert, bisherige Zuordnung bleibt erhalten");
    for _ in 0..3 {
        trial.observe(a, a);
        trial.observe(b, b);
    }
    assert_eq!(trial.contact_count(), 2);
    assert_eq!(trial.verify(|i, j| i != j), Err(Rejection::Contract));
    let next = trial.verify(|i, j| i == j).unwrap();
    assert_eq!(stable.target(0), Some(1));
    assert_eq!(next.target(0), Some(0));
    assert_eq!(next.target(2), None);
    println!("Nach Vertragswechsel {next:?}");
}
