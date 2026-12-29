use autoapi::{AutoApi, Discover, Policy, observe};
#[path = "../examples/device/station.rs"]
mod original;
autoapi::discover_file!(mod instrumented, "examples/device/station.rs");

#[test]
fn same_rust_source_with_and_without_instrumentation() {
    let mut plain = original::Station::default();
    let mut traced = instrumented::Station::default();
    let (_, log) = observe(|| {
        assert_eq!(original::get_temperature(), instrumented::get_temperature());
        assert_eq!(plain.status(), traced.status());
        for x in 0..=u8::MAX {
            assert_eq!(plain.pulse(x), traced.pulse(x));
            assert_eq!(plain.sample(), traced.sample());
        }
    });
    let calls = log.events.iter().filter(|event| {
        matches!(
            event,
            autoapi::Event::Call {
                method: "pulse",
                ..
            }
        )
    });
    assert_eq!(calls.count(), 256);
    assert_eq!(instrumented::autoapi_functions()[0].name, "get_temperature");
    assert_eq!(instrumented::Station::inventory().len(), 3);
    let mut api = AutoApi::new(traced, Policy::isolated()).unwrap();
    assert!(api.set("sample", 26));
    assert_eq!(api.state().sample(), 26);
}
