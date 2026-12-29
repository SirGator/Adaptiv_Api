use autoapi::{
    AutoApi, Basis, Datum, Discover, Event, Phase, Policy, Quantity, Reply, Request, Role, Unit,
    observe,
};

#[derive(Clone, Default)]
struct Station {
    temperature_celsius: i16,
    status_code: u8,
}

#[autoapi::discover]
impl Station {
    pub fn temperature(&self) -> i16 {
        self.temperature_celsius
    }
    pub fn status_code(&self) -> u8 {
        self.status_code
    }

    // No naming convention ties this function to the temperature getter.
    pub fn pulse(&mut self, step: u8) -> bool {
        if step > 30 {
            return false;
        }
        self.temperature_celsius = 10 + 2 * i16::from(step);
        self.temperature() >= 10
    }

    pub fn export(&self, _pretty: bool) -> String {
        panic!("metadata only")
    }
    pub fn clear(&mut self) {
        panic!("not a writer")
    }
    pub fn identity<T>(&self, item: T) -> T {
        item
    }
    pub const fn constant(&self) -> i64 {
        42
    }

    #[autoapi(skip)]
    pub fn secret(&self) -> i64 {
        panic!("opted out")
    }

    fn private(&self) -> i64 {
        1
    }

    #[cfg(any())]
    pub fn absent(&self) -> i64 {
        panic!()
    }
}

#[test]
fn inventory_is_passive_and_explains_the_shape_of_methods() {
    let (list, trace) = observe(Station::inventory);
    assert!(trace.events.is_empty());
    assert_eq!(list.len(), 7);
    let pulse = list.iter().find(|m| m.name == "pulse").unwrap();
    assert_eq!(pulse.role, Role::Writer);
    assert_eq!(pulse.parameters.len(), 1);
    assert_eq!(pulse.parameters[0].name, "step");
    assert_eq!(pulse.parameters[0].ty, "u8");
    assert_eq!(pulse.output, "bool");
    assert_eq!(pulse.fields, ["temperature_celsius"]);
    assert_eq!(pulse.calls, ["temperature"]);
    assert!(pulse.signature.contains("pulse"));
    for name in ["clear", "export", "identity", "constant"] {
        assert_eq!(
            list.iter().find(|m| m.name == name).unwrap().role,
            Role::Metadata
        );
    }
    assert!(
        list.iter()
            .all(|m| !matches!(m.name, "secret" | "private" | "absent"))
    );
    let mut s = Station::default();
    assert_eq!(s.private(), 1);
    assert_eq!(s.constant(), 42);
    assert_eq!(s.identity("abc"), "abc");
    // Check ordinary Rust visibility without executing these functions.
    let _ = (Station::secret, Station::clear, Station::export);
    assert!(s.pulse(2));
}

#[test]
fn direct_calls_preserve_early_returns_and_capture_nested_dependencies() {
    let mut device = Station::default();
    let (_, trace) = observe(|| {
        assert!(device.pulse(4));
        assert!(!device.pulse(31));
    });
    assert!(matches!(
        trace.events.as_slice(),
        [
            Event::Call {
                id: 0,
                parent: None,
                method: "pulse",
                inputs:first,
                output: Some(Datum::Bool(true)),
                ..
            },
            Event::Call {
                id: 1,
                parent: Some(0),
                method: "temperature",
                output: Some(Datum::Integer(18)),
                ..
            },
            Event::Call {
                id: 2,
                inputs: last,
                parent: None,
                method: "pulse",
                output: Some(Datum::Bool(false)),
                ..
            },
        ] if first==&[Datum::Integer(4)] && last==&[Datum::Integer(31)]
    ));
    assert_eq!(device.temperature(), 18);
}

#[test]
fn read_only_policy_does_not_probe_any_writer_or_grant_hidden_access() {
    let (result, trace) = observe(|| AutoApi::new(Station::default(), Policy::default()));
    let mut api = result.unwrap();
    assert_eq!(api.adaptation().probe_calls, 0);
    assert!(trace.events.is_empty());
    assert_eq!(api.describe().len(), 2);
    assert!(api.describe().iter().all(|c| !c.writable));
    assert!(!api.set("temperature", 20));
    for name in ["private", "secret", "export", "pulse", "clear"] {
        assert!(matches!(
            api.handle(Request::Read { name: name.into() }),
            Reply::Error(_)
        ));
    }
    let restricted = AutoApi::new(
        Station::default(),
        Policy::isolated().filter(|m| m.role != Role::Writer),
    )
    .unwrap();
    assert_eq!(restricted.adaptation().probe_calls, 0);
}

#[test]
fn learns_from_observed_state_not_from_position_and_checks_integer_widths() {
    let (result, trace) = observe(|| AutoApi::new(Station::default(), Policy::isolated()));
    let mut api = result.unwrap();
    let t = &api.describe()[0];
    assert_eq!(
        t.meaning.resolved(),
        Some((Quantity::Temperature, Unit::Celsius))
    );
    assert_eq!(t.meaning.basis, Basis::Both);
    assert_eq!(t.native_type, "i16");
    assert!(t.writable);
    assert_eq!(api.adaptation().read_only, ["status_code"]);
    let route = api.route("temperature").unwrap();
    assert_eq!((route.writer, route.slope, route.offset), ("pulse", 2, 10));
    assert_eq!(api.state().temperature(), 0);
    assert_eq!(
        trace
            .events
            .iter()
            .filter(|e| matches!(
                e,
                Event::Change {
                    phase: Phase::Probe,
                    ..
                }
            ))
            .count(),
        16
    );
    let (_, trace) = observe(|| {
        assert!(api.set("temperature", 30));
        assert!(!api.set("temperature", 31));
        assert!(!api.set("temperature", 8)); // negative raw value cannot narrow to u8
        assert!(!api.set("temperature", 522)); // 256 cannot wrap to zero
        assert!(!api.set("status_code", 42));
    });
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
        1
    );
    assert!(trace.events.contains(&Event::Change {
        phase: Phase::Commit,
        writer: "pulse",
        input: 10,
        channel: "temperature",
        before: 0,
        after: 30
    }));
    assert_eq!(api.state().temperature(), 30);
}

#[test]
fn read_only_attributes_cannot_be_overridden_by_learning() {
    #[derive(Clone)]
    struct State(i64, i64);
    #[autoapi::discover]
    impl State {
        #[autoapi(read_only)]
        pub fn calibration(&self) -> i64 {
            self.1
        }
        pub fn position(&self) -> i64 {
            self.0
        }
        pub fn move_to(&mut self, x: i64) -> bool {
            self.0 = x;
            self.1 = x;
            true
        }
    }
    assert!(matches!(
        AutoApi::new(State(0, 0), Policy::isolated()),
        Err("writer changes a read-only channel")
    ));
}

#[test]
fn contradictory_quantities_and_units_block_otherwise_valid_numeric_paths() {
    #[derive(Clone)]
    struct State(i64);
    #[autoapi::discover]
    impl State {
        pub fn brightness_percent(&self) -> i64 {
            self.0
        }
        pub fn set_volume(&mut self, x: i64) -> bool {
            self.0 = x;
            true
        }
    }
    assert!(AutoApi::new(State(0), Policy::isolated()).is_err());
    #[derive(Clone)]
    struct Weather(i64);
    #[autoapi::discover]
    impl Weather {
        pub fn temperature_celsius(&self) -> i64 {
            self.0
        }
        pub fn set_temperature_fahrenheit(&mut self, x: i64) -> bool {
            self.0 = x;
            true
        }
    }
    assert!(AutoApi::new(Weather(0), Policy::isolated()).is_err());
}

#[test]
fn trace_is_bounded_nested_and_thread_local() {
    let device = Station::default();
    let (inner, outer) = observe(|| {
        let (_, inner) = observe(|| device.temperature());
        std::thread::spawn(|| Station::default().temperature())
            .join()
            .unwrap();
        for _ in 0..4100 {
            device.status_code();
        }
        inner
    });
    assert_eq!(inner.events.len(), 1);
    assert_eq!(outer.events.len(), 4096);
    assert_eq!(outer.dropped, 4);
    assert!(outer.events.iter().all(|e| matches!(
        e,
        Event::Call {
            method: "status_code",
            ..
        }
    )));
}

#[autoapi::discover]
mod software {
    pub fn get_temperature() -> f64 {
        21.5
    }
    pub fn set_temperature(value: f64) -> bool {
        value > get_temperature()
    }
    pub fn combine(a: i16, b: f32) -> f64 {
        f64::from(a) + f64::from(b)
    }
    pub fn cancel() {
        panic!("cancelled")
    }
    #[autoapi(skip)]
    pub fn hidden() -> u8 {
        3
    }
    pub(crate) fn internal() -> i32 {
        6
    }
    #[derive(Clone, Default)]
    pub struct Valve {
        value: u8,
    }
    impl Valve {
        pub fn brightness_percent(&self) -> u8 {
            self.value
        }
    }
    impl Valve {
        pub fn drive(&mut self, arg: u8) -> bool {
            self.value = arg;
            true
        }
    }
}

#[test]
fn one_module_enumerates_free_functions_and_combines_inherent_impls() {
    let (functions, trace) = observe(software::autoapi_functions);
    assert!(trace.events.is_empty());
    assert_eq!(functions.len(), 4);
    assert!(
        functions
            .iter()
            .all(|m| m.role == Role::Metadata && m.traced)
    );
    assert_eq!(functions[0].output, "f64");
    assert_eq!(functions[1].calls, ["get_temperature"]);
    assert_eq!(functions[1].parameters[0].ty, "f64");
    assert_eq!(functions[2].parameters.len(), 2);

    let (_, trace) = observe(|| {
        assert!(software::set_temperature(24.5));
        assert_eq!(software::combine(10, 0.25), 10.25);
        assert_eq!(software::hidden(), 3);
        assert_eq!(software::internal(), 6);
    });
    assert!(matches!(trace.events.as_slice(), [
        Event::Call { id: 0, parent: None, method: "set_temperature", inputs: a, output: Some(Datum::Bool(true)), .. },
        Event::Call { id: 1, parent: Some(0), method: "get_temperature", output: Some(Datum::Float(21.5)), .. },
        Event::Call { id: 2, parent: None, method: "combine", inputs: b, output: Some(Datum::Float(10.25)), .. },
    ] if a==&[Datum::Float(24.5)] && b==&[Datum::Integer(10), Datum::Float(0.25)]));
    assert_eq!(software::Valve::inventory().len(), 2);
    let mut api = AutoApi::new(software::Valve::default(), Policy::isolated()).unwrap();
    assert!(api.set("brightness_percent", 70));
    assert_eq!(api.state().brightness_percent(), 70);
}

#[test]
fn nested_panics_restore_the_surrounding_scope_and_call_parent() {
    let (_, trace) = observe(|| {
        assert!(std::panic::catch_unwind(|| observe(software::cancel)).is_err());
        assert!(std::panic::catch_unwind(software::cancel).is_err());
        software::get_temperature()
    });
    assert!(matches!(
        trace.events.as_slice(),
        [
            Event::Call {
                method: "cancel",
                output: None,
                ..
            },
            Event::Call {
                method: "get_temperature",
                parent: None,
                output: Some(Datum::Float(21.5)),
                ..
            }
        ]
    ));
}

#[test]
fn normal_operations_observe_only_approved_state_without_inserting_synthetic_calls() {
    struct Simulation {
        temperature_celsius: i16,
    }
    #[autoapi::discover]
    impl Simulation {
        pub fn temperature(&self) -> i16 {
            self.temperature_celsius
        }
        pub fn excluded(&self) -> i16 {
            panic!("denied by first filter")
        }
        #[autoapi(versions(2))]
        pub fn future(&self) -> i16 {
            panic!("not in current version")
        }
        pub fn move_by(&mut self, step: i16) {
            self.temperature_celsius += step;
        }
    }
    let mut device = Simulation {
        temperature_celsius: 18,
    };
    let policy = Policy::read_only()
        .revision(1)
        .filter(|m| m.name != "excluded")
        .filter(|m| !matches!(m.role, Role::Writer));
    let ((result, trace), outer) = observe(|| {
        autoapi::observe_state(&mut device, &policy, |s| {
            s.move_by(2);
            s.move_by(3);
            "done"
        })
    });
    assert_eq!(result, "done");
    assert!(outer.events.is_empty());
    assert!(matches!(
        trace.events.as_slice(),
        [
            Event::Call {
                method: "move_by",
                output: Some(Datum::Unit),
                ..
            },
            Event::Call {
                method: "move_by",
                output: Some(Datum::Unit),
                ..
            },
            Event::Transition {
                channel: "temperature",
                before: 18,
                after: 23
            }
        ]
    ));
    assert_eq!(device.temperature(), 23);
    let _ = (Simulation::excluded, Simulation::future);
}

#[test]
fn unchanged_numbers_do_not_mask_updates_to_types_or_meaning() {
    // All versions accept exactly the same probe values and produce 1:1 deltas.
    #[derive(Clone, Default)]
    struct V1 {
        temperature_celsius: i16,
    }
    #[autoapi::discover]
    impl V1 {
        pub fn sample(&self) -> i16 {
            self.temperature_celsius
        }
        pub fn drive(&mut self, value: i16) -> bool {
            self.temperature_celsius = value;
            true
        }
    }
    #[derive(Clone, Default)]
    struct V2 {
        temperature_celsius: i16,
    }
    #[autoapi::discover]
    impl V2 {
        pub fn sample(&self) -> i16 {
            self.temperature_celsius
        }
        pub fn drive(&mut self, value: u8) -> bool {
            self.temperature_celsius = i16::from(value);
            true
        }
        pub fn status(&self) -> i64 {
            42
        }
    }
    #[derive(Clone, Default)]
    struct V3 {
        temperature_fahrenheit: i16,
    }
    #[autoapi::discover]
    impl V3 {
        pub fn sample(&self) -> i16 {
            self.temperature_fahrenheit
        }
        pub fn drive(&mut self, value: u8) -> bool {
            self.temperature_fahrenheit = i16::from(value);
            true
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let mut store = autoapi::AdapterStore::open(dir.path(), "device").unwrap();
    let api = AutoApi::new(V1::default(), Policy::isolated()).unwrap();
    store.save(1, &api.adapter()).unwrap();
    drop(store);
    let store = autoapi::AdapterStore::open(dir.path(), "device").unwrap();
    let warm = AutoApi::with_adapter(V1::default(), Policy::isolated(), store.adapter()).unwrap();
    assert_eq!(warm.adaptation().reused, ["sample"]);
    assert_eq!(warm.adaptation().learning_frames, 0);
    let mut v2 = AutoApi::with_adapter(V2::default(), Policy::isolated(), store.adapter()).unwrap();
    assert_eq!(v2.adaptation().retrained, ["sample"]);
    assert_eq!(v2.adaptation().read_only, ["status"]);
    assert_eq!(v2.adaptation().learning_frames, 3);
    assert!(!v2.set("sample", -1));
    let v3 = AutoApi::with_adapter(V3::default(), Policy::isolated(), &v2.adapter()).unwrap();
    assert_eq!(v3.adaptation().retrained, ["sample"]);
    assert_eq!(v3.describe()[0].meaning.unit, Some(Unit::Fahrenheit));
    assert_eq!(v3.adaptation().learning_frames, 3);
    let locked = AutoApi::with_adapter(V3::default(), Policy::read_only(), &v3.adapter()).unwrap();
    assert_eq!(locked.adaptation().removed, ["sample"]);
    assert_eq!(locked.adaptation().probe_calls, 0);
}

#[test]
fn verified_writers_can_explain_opaque_readers_without_guessing_a_scale() {
    #[derive(Clone, Default)]
    struct Dial(u8, u16, i16);
    #[autoapi::discover]
    impl Dial {
        pub fn first(&self) -> u8 {
            self.0
        }
        pub fn second(&self) -> u16 {
            self.1
        }
        pub fn third(&self) -> i16 {
            self.2
        }
        pub fn set_volume_percent(&mut self, value: u8) -> bool {
            self.0 = value;
            true
        }
        pub fn update(&mut self, brightness_percent: u8) -> bool {
            self.1 = u16::from(brightness_percent) * 2;
            true
        }
        pub fn drive(&mut self, x: i16) -> bool {
            self.2 = x;
            true
        }
    }
    let readonly = AutoApi::new(Dial::default(), Policy::read_only()).unwrap();
    assert!(
        readonly
            .describe()
            .iter()
            .all(|c| c.meaning.basis == Basis::Unknown)
    );
    assert!(readonly.effects().is_empty());
    let api = AutoApi::new(Dial::default(), Policy::isolated()).unwrap();
    let effects = api.effects();
    assert_eq!(effects.len(), 3);
    assert_eq!(effects[0].channel, "first");
    assert_eq!(effects[0].writer, "set_volume_percent");
    assert_eq!(effects[0].accepted_probes, 16);
    assert_eq!(effects[0].meaning.basis, Basis::VerifiedWriter);
    assert_eq!(
        effects[0].meaning.resolved(),
        Some((Quantity::Volume, Unit::Percent))
    );
    assert_eq!(effects[1].meaning.quantity, Some(Quantity::Brightness));
    assert_eq!(effects[1].meaning.unit, None);
    assert_eq!(effects[1].slope, 2);
    assert_eq!(effects[2].meaning.basis, Basis::Unknown);
    assert_eq!(api.describe()[0].meaning, effects[0].meaning);
    let public = serde_json::to_string(&api.describe()).unwrap();
    assert!(!public.contains("set_volume_percent"));
    assert!(!public.contains("drive"));
}

#[test]
fn a_contradictory_unit_on_an_otherwise_unknown_label_is_not_ignored() {
    #[derive(Clone, Default)]
    struct Sensor {
        temperature_celsius: i16,
    }
    #[autoapi::discover]
    impl Sensor {
        pub fn sample_fahrenheit(&self) -> i16 {
            self.temperature_celsius
        }
        pub fn turn(&mut self, x: i16) -> bool {
            self.temperature_celsius = x;
            true
        }
    }
    let read = AutoApi::new(Sensor::default(), Policy::read_only()).unwrap();
    assert_eq!(read.describe()[0].meaning.basis, Basis::Conflict);
    assert!(read.describe()[0].meaning.resolved().is_none());
    assert!(AutoApi::new(Sensor::default(), Policy::isolated()).is_err());
}

#[test]
fn the_host_can_protect_private_state_during_calibration_preview_and_commit() {
    #[derive(Clone, Default)]
    struct Device {
        brightness_percent: u8,
        locked: bool,
        broken: bool,
    }
    #[autoapi::discover]
    impl Device {
        pub fn brightness(&self) -> u8 {
            self.brightness_percent
        }
        pub fn update(&mut self, x: u8) -> bool {
            self.brightness_percent = x;
            if self.broken || x == 42 {
                self.locked = true;
            }
            true
        }
    }
    let previous = AutoApi::new(Device::default(), Policy::isolated())
        .unwrap()
        .adapter();
    let policy = Policy::<Device>::isolated()
        .guard(|_, old, new| old.locked == new.locked)
        .guard(|_, _, new| new.brightness_percent <= 90);
    let mut api = AutoApi::with_adapter(Device::default(), policy.clone(), &previous).unwrap();
    assert_eq!(api.adaptation().reused, ["brightness"]);
    assert!(api.set("brightness", 41));
    assert!(!api.set("brightness", 42));
    assert!(!api.set("brightness", 91));
    let channel = api.describe().remove(0);
    for command in [
        Request::Preview {
            channel: channel.clone(),
            value: 42,
        },
        Request::Deliver { channel, value: 42 },
    ] {
        assert!(matches!(api.handle(command), Reply::Error(_)));
    }
    assert_eq!(api.state().brightness(), 41);
    assert!(!api.state().locked);
    let candidate = Device {
        broken: true,
        ..Device::default()
    };
    assert!(matches!(
        AutoApi::with_adapter(candidate, policy, &api.adapter()),
        Err("writer violates a host guard")
    ));
    assert_eq!(api.state().brightness(), 41);
}

#[test]
#[cfg(panic = "unwind")]
fn panicking_trials_cannot_replace_the_active_state_or_poison_the_observer() {
    #[derive(Clone, Default)]
    struct Dial(u8, bool);
    #[autoapi::discover]
    impl Dial {
        pub fn volume_percent(&self) -> u8 {
            self.0
        }
        pub fn adjust(&mut self, input: u8) -> bool {
            self.0 = input;
            assert!(!self.1 && input != 42, "faulty writer");
            true
        }
    }
    let mut api = AutoApi::new(Dial::default(), Policy::isolated()).unwrap();
    assert!(api.set("volume_percent", 30));
    let before = api.adapter();
    let (result, trace) = observe(|| {
        assert!(!api.set("volume_percent", 42));
        assert_eq!(api.state().volume_percent(), 30);
        AutoApi::with_adapter(Dial(30, true), Policy::isolated(), &before)
    });
    assert!(matches!(result, Err("isolated host operation panicked")));
    assert_eq!(api.adapter(), before);
    assert_eq!(
        trace
            .events
            .iter()
            .filter(|e| matches!(
                e,
                Event::Call {
                    method: "adjust",
                    output: None,
                    ..
                }
            ))
            .count(),
        2
    );
    assert!(api.set("volume_percent", 31));
    assert_eq!(api.state().volume_percent(), 31);
}
