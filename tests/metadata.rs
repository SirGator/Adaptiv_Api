use autoapi::{AutoApi, Basis, Bridge, Discover, Policy, Quantity, Role, Unit, observe};

#[derive(Clone, Default)]
struct Source;

#[autoapi::discover]
impl Source {
    /// Temperatur in Grad Fahrenheit.
    /// Additional details are not part of the semantic hint.
    pub fn a(&self) -> u8 {
        95
    }

    /// Relative humidity in percent.
    pub fn b(&self) -> i16 {
        45
    }

    /// This does not measure temperature in Celsius.
    pub fn c(&self) -> i16 {
        35
    }

    /// Temperature in Fahrenheit and humidity in percent.
    pub fn d(&self) -> i16 {
        35
    }

    pub fn lese_helligkeit_prozent(&self) -> u8 {
        45
    }
}

#[derive(Clone, Default)]
struct Destination(u8, u8, u8);

#[autoapi::discover]
impl Destination {
    pub fn temperature_celsius(&self) -> u8 {
        self.0
    }
    /// Luftfeuchtigkeit in Prozent.
    pub fn x(&self) -> u8 {
        self.1
    }
    pub fn lautstärke_prozent(&self) -> u8 {
        self.2
    }
    pub fn one(&mut self, value: u8) -> bool {
        self.1 = value;
        true
    }
    pub fn two(&mut self, value: u8) -> bool {
        self.0 = value;
        true
    }
    pub fn three(&mut self, value: u8) -> bool {
        self.2 = value;
        true
    }
}

#[test]
fn existing_documentation_and_multilingual_names_supply_conservative_hints() {
    let source = AutoApi::new(Source, Policy::read_only()).unwrap();
    let dest = AutoApi::new(Destination::default(), Policy::isolated()).unwrap();
    let declarations = Source::inventory();
    assert_eq!(declarations[0].summary, "Temperatur in Grad Fahrenheit.");
    let channels = source.describe();
    assert_eq!(channels[0].meaning.basis, Basis::Documentation);
    assert_eq!(
        channels[0].meaning.resolved(),
        Some((Quantity::Temperature, Unit::Fahrenheit))
    );
    assert_eq!(
        channels[1].meaning.resolved(),
        Some((Quantity::RelativeHumidity, Unit::Percent))
    );
    assert_eq!(channels[2].meaning.basis, Basis::Unknown);
    assert_eq!(channels[3].meaning.basis, Basis::Unknown);
    assert_eq!(
        channels[4].meaning.resolved(),
        Some((Quantity::Brightness, Unit::Percent))
    );
    assert!(
        !serde_json::to_string(&channels)
            .unwrap()
            .contains("Grad Fahrenheit")
    );
    let bridge = Bridge::plan(channels, dest.describe()).unwrap();
    let pairs = bridge
        .proposals()
        .iter()
        .map(|p| (p.source.name.as_str(), p.target.name.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(pairs, [("a", "temperature_celsius"), ("b", "x")]);
    assert!(!bridge.ready());
}

#[test]
fn a_misleading_summary_blocks_the_candidate() {
    #[derive(Clone, Default)]
    struct Dial(u8);
    #[autoapi::discover]
    impl Dial {
        /// Helligkeit in Prozent.
        pub fn volume_percent(&self) -> u8 {
            self.0
        }
        pub fn adjust(&mut self, value: u8) -> bool {
            self.0 = value;
            true
        }
    }
    assert_eq!(Dial::inventory()[0].meaning().basis, Basis::Conflict);
    assert!(matches!(
        AutoApi::new(Dial::default(), Policy::isolated()),
        Err("conflicting reader metadata")
    ));
}

#[test]
fn unsupported_signatures_never_enter_the_active_registry() {
    #[derive(Clone, Default)]
    struct Device;
    #[autoapi::discover]
    impl Device {
        pub fn status(&self) -> u32 {
            4
        }
        pub async fn deferred(&self) -> i64 {
            panic!("async function was invoked")
        }
        pub unsafe fn dangerous(&self) -> i64 {
            panic!("unsafe function was invoked")
        }
        pub extern "C" fn foreign(&self) -> i64 {
            7
        }
        #[track_caller]
        pub fn tracked(&self) -> i64 {
            panic!("caller-sensitive method was invoked")
        }
        pub fn generic<T>(&self, _input: T) -> i64 {
            3
        }
        pub fn text(&self) -> &'static str {
            "secret"
        }
        pub fn too_wide(&self) -> u64 {
            u64::MAX
        }
        pub fn floats(&self) -> f64 {
            21.5
        }
        pub fn recorded_only(&mut self, _x: i64, _y: i64) -> bool {
            panic!("unapproved call")
        }
    }
    let list = Device::inventory();
    assert_eq!(list.len(), 10);
    assert!(list[1..].iter().all(|m| m.role == Role::Metadata));
    assert!(list[1..8].iter().all(|m| !m.traced));
    assert!(list[8..].iter().all(|m| m.traced));
    let (api, trace) = observe(|| AutoApi::new(Device, Policy::isolated()).unwrap());
    assert_eq!(api.describe().len(), 1);
    assert_eq!(api.adaptation().probe_calls, 0);
    assert!(trace.events.iter().all(|e| matches!(
        e,
        autoapi::Event::Call {
            method: "status",
            ..
        }
    )));
    let _ = (
        Device::deferred,
        Device::dangerous,
        Device::foreign,
        Device::tracked,
        Device::generic::<i16>,
        Device::text,
        Device::too_wide,
        Device::floats,
        Device::recorded_only,
    );
}

#[autoapi::discover]
mod conditional {
    #[cfg_attr(all(), cfg(any()))]
    pub fn removed() -> u8 {
        panic!("missing")
    }

    #[cfg_attr(all(), inline(always), cfg(all()))]
    pub fn present() -> u8 {
        1
    }

    #[derive(Clone)]
    pub struct State;

    #[cfg_attr(all(), cfg(any()))]
    impl State {
        pub fn disabled(&self) -> u8 {
            0
        }
    }
    impl State {
        #[cfg_attr(all(), cfg_attr(all(), cfg(any())))]
        pub fn missing(&self) -> u8 {
            0
        }

        #[cfg_attr(all(), inline(never))]
        pub fn visible(&self) -> u8 {
            1
        }
    }
}

#[test]
fn conditional_compilation_removes_callbacks_and_metadata_together() {
    let functions = conditional::autoapi_functions();
    assert_eq!(functions.len(), 1);
    assert_eq!(functions[0].name, "present");
    assert_eq!(conditional::present(), 1);
    let list = conditional::State::inventory();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "visible");
    assert_eq!(conditional::State.visible(), 1);
}
