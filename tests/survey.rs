use autoapi::{Event, Policy, Quantity, Survey, Unit, observe};

#[derive(Clone, Default)]
struct Machine {
    temperature_celsius: i16,
    brightness_percent: u8,
}

#[autoapi::discover]
impl Machine {
    pub fn first(&self) -> i16 {
        self.temperature_celsius
    }
    pub fn second(&self) -> u8 {
        self.brightness_percent
    }
    pub fn pulse(&mut self, step: u8) -> bool {
        if step > 30 {
            return false;
        }
        self.temperature_celsius = 10 + 2 * i16::from(step);
        self.first() >= 10
    }
    pub fn unused(&mut self, _step: u8) -> bool {
        panic!("this writer must never be probed")
    }
    pub fn adjust(&mut self, x: u8) -> bool {
        self.brightness_percent = x;
        true
    }
}

fn sequence(policy: Policy<Machine>) -> (Machine, Survey<Machine>) {
    let mut device = Machine::default();
    let mut survey = Survey::new(policy);
    for input in 17..=21 {
        let (ok, trace) = survey.observe(&mut device, |s| s.pulse(input));
        assert!(ok);
        assert!(matches!(
            trace.events.as_slice(),
            [
                Event::Call {
                    method: "pulse",
                    ..
                },
                Event::Call {
                    method: "first",
                    parent: Some(0),
                    ..
                },
                Event::Transition {
                    channel: "first",
                    ..
                }
            ]
        ));
        assert_eq!(survey.hypotheses().len(), usize::from(input == 21));
    }
    (device, survey)
}

#[test]
fn learns_from_host_calls_then_checks_only_the_observed_writer_on_fresh_copies() {
    let (device, survey) = sequence(Policy::isolated());
    let h = survey.hypotheses()[0];
    assert_eq!(
        (h.writer, h.channel, h.slope, h.offset),
        ("pulse", "first", 2, 10)
    );
    assert_eq!(device.first(), 52);
    let (result, trace) = observe(|| survey.verify(device));
    let mut api = result.unwrap();
    assert_eq!(api.state().first(), 52);
    assert_eq!(api.adaptation().probe_calls, 16);
    assert_eq!(api.adaptation().learning_frames, 0);
    assert_eq!(api.adaptation().read_only, ["second"]);
    assert_eq!(
        api.effects()[0].meaning.resolved(),
        Some((Quantity::Temperature, Unit::Celsius))
    );
    assert_eq!(
        trace
            .events
            .iter()
            .filter(|e| matches!(
                e,
                Event::Call {
                    method: "pulse",
                    ..
                }
            ))
            .count(),
        16
    );
    assert!(!api.set("second", 50));
    assert!(api.set("first", 32));
    assert_eq!(api.state().first(), 32);
}

#[test]
fn passive_evidence_never_grants_write_access_or_overrides_a_filter() {
    let (device, survey) = sequence(Policy::read_only());
    let mut api = survey.verify(device).unwrap();
    assert_eq!(api.adaptation().probe_calls, 0);
    assert!(!api.set("first", 52));
    let mut survey = Survey::new(Policy::isolated().filter(|m| m.name != "pulse"));
    let mut device = Machine::default();
    for x in 1..=7 {
        survey.observe(&mut device, |s| s.pulse(x));
    }
    assert!(survey.hypotheses().is_empty());
    assert_eq!(survey.verify(device).unwrap().adaptation().probe_calls, 0);
}

#[test]
fn repeated_ambiguous_failed_and_incomplete_events_do_not_consolidate() {
    let mut survey = Survey::new(Policy::isolated());
    let mut device = Machine::default();
    for x in 1..=10 {
        survey.observe(&mut device, |s| s.pulse(31));
        survey.observe(&mut device, |s| s.pulse(1 + x % 2));
        survey.observe(&mut device, |s| {
            s.pulse(x);
            s.adjust(x);
        });
        survey.observe(&mut device, |s| {
            s.pulse(x + 1);
            for _ in 0..4096 {
                s.first();
            }
        });
    }
    assert!(survey.hypotheses().is_empty());
    assert_eq!(survey.verify(device).unwrap().adaptation().probe_calls, 0);
}

#[test]
fn apparent_correlation_is_rejected_if_independent_probes_disagree() {
    let mut survey = Survey::new(Policy::isolated());
    let mut device = Machine::default();
    for x in 17..=21 {
        survey.observe(&mut device, |s| {
            s.pulse(x);
            // Simulate an uninstrumented action correlated with this writer.
            s.temperature_celsius += 7;
        });
    }
    assert_eq!(survey.hypotheses()[0].offset, 17);
    assert!(matches!(
        survey.verify(device),
        Err("isolated probes contradict observed behavior")
    ));
}

#[test]
fn contradictory_followup_data_quarantines_only_the_affected_candidate() {
    let (mut device, mut survey) = sequence(Policy::isolated());
    survey.observe(&mut device, |s| {
        s.pulse(22);
        s.brightness_percent = 50;
    });
    assert!(survey.hypotheses().is_empty());
    for x in 1..=5 {
        survey.observe(&mut device, |s| s.adjust(x));
    }
    assert_eq!(survey.hypotheses()[0].writer, "adjust");
    let mut api = survey.verify(device).unwrap();
    assert_eq!(api.adaptation().probe_calls, 16);
    assert!(api.set("second", 40));
    assert!(!api.set("first", 40));
}
