//! Conservative, inspectable language and unit rules. Numeric ranges never
//! supply the meaning of a channel. Unknown vocabulary stays unresolved.
use crate::{AutoApi, Method, Role};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quantity {
    Temperature,
    RelativeHumidity,
    Brightness,
    Volume,
    RotationSpeed,
    Pressure,
    Ventilation,
    Shade,
    Balance,
    Bass,
    Reverb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Celsius,
    Fahrenheit,
    Percent,
    Permille,
    Rpm,
    Pascal,
    Kilopascal,
}

impl Unit {
    fn supports(self, quantity: Quantity) -> bool {
        use Quantity::*;
        match self {
            Self::Celsius | Self::Fahrenheit => quantity == Temperature,
            Self::Percent | Self::Permille => matches!(
                quantity,
                RelativeHumidity | Brightness | Volume | Ventilation | Shade | Reverb
            ),
            Self::Rpm => quantity == RotationSpeed,
            Self::Pascal | Self::Kilopascal => quantity == Pressure,
        }
    }

    /// Convert exactly using widened integers. Never round a requested value.
    pub fn convert(self, value: i64, target: Self) -> Option<i64> {
        use Unit::*;
        let x = i128::from(value);
        let (num, den) = match (self, target) {
            (a, b) if a == b => return Some(value),
            (Celsius, Fahrenheit) => (9 * x + 160, 5),
            (Fahrenheit, Celsius) => (5 * (x - 32), 9),
            (Percent, Permille) => (10 * x, 1),
            (Permille, Percent) => (x, 10),
            (Pascal, Kilopascal) => (x, 1000),
            (Kilopascal, Pascal) => (1000 * x, 1),
            _ => return None,
        };
        if num % den != 0 {
            return None;
        }
        i64::try_from(num / den).ok()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    Unknown,
    Name,
    ReturnedField,
    Both,
    Documentation,
    /// A verified local writer supplied a missing quantity or unit.
    VerifiedWriter,
    Conflict,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Meaning {
    pub quantity: Option<Quantity>,
    pub unit: Option<Unit>,
    pub basis: Basis,
}

impl Meaning {
    pub fn resolved(self) -> Option<(Quantity, Unit)> {
        let q = self.quantity?;
        let u = self.unit?;
        (u.supports(q) && !matches!(self.basis, Basis::Conflict | Basis::Unknown)).then_some((q, u))
    }
}

/// A public channel. Private identifiers, writer names and values are not
/// part of the description. Access is derived from the verified live host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Channel {
    pub name: String,
    pub native_type: String,
    pub revision: Option<u8>,
    pub writable: bool,
    pub meaning: Meaning,
}

impl Channel {
    /// Bounds of the declared Rust type, independent of application limits.
    pub fn represents(&self, value: i64) -> bool {
        match self.native_type.as_str() {
            "i8" => i8::try_from(value).is_ok(),
            "i16" => i16::try_from(value).is_ok(),
            "i32" => i32::try_from(value).is_ok(),
            "i64" => true,
            "u8" => u8::try_from(value).is_ok(),
            "u16" => u16::try_from(value).is_ok(),
            "u32" => u32::try_from(value).is_ok(),
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Hint {
    quantity: Option<Quantity>,
    unit: Option<Unit>,
}

impl Hint {
    fn merge(self, other: Self) -> Option<Self> {
        if self
            .quantity
            .zip(other.quantity)
            .is_some_and(|(a, b)| a != b)
            || self.unit.zip(other.unit).is_some_and(|(a, b)| a != b)
        {
            return None;
        }
        let quantity = self.quantity.or(other.quantity);
        let unit = self.unit.or(other.unit);
        if quantity.zip(unit).is_some_and(|(q, u)| !u.supports(q)) {
            return None;
        }
        Some(Self { quantity, unit })
    }
}

fn hint(name: &str) -> Hint {
    let name = name.trim_start_matches("mut ").trim_start_matches('_');
    let name = [
        "get_", "read_", "measure_", "set_", "write_", "update_", "lese_", "messe_", "setze_",
    ]
    .into_iter()
    .find_map(|prefix| name.strip_prefix(prefix))
    .unwrap_or(name);
    let (term, unit) = if let Some((term, suffix)) = name.rsplit_once('_')
        && let Some(unit) = match suffix {
            "fahrenheit" => Some(Unit::Fahrenheit),
            "celsius" => Some(Unit::Celsius),
            "percent" | "prozent" => Some(Unit::Percent),
            "permille" | "promille" => Some(Unit::Permille),
            "rpm" => Some(Unit::Rpm),
            "pa" | "pascal" => Some(Unit::Pascal),
            "kpa" | "kilopascal" => Some(Unit::Kilopascal),
            _ => None,
        } {
        (term, Some(unit))
    } else {
        (name, None)
    };
    let quantity = match term {
        "temperature" | "temp" | "temperatur" => Quantity::Temperature,
        "relative_humidity" | "humidity" | "luftfeuchtigkeit" | "relative_luftfeuchtigkeit" => {
            Quantity::RelativeHumidity
        }
        "brightness" | "helligkeit" => Quantity::Brightness,
        "volume" | "audio_volume" | "lautstärke" | "lautstaerke" => Quantity::Volume,
        "rpm" if unit.is_none() => {
            return Hint {
                quantity: Some(Quantity::RotationSpeed),
                unit: Some(Unit::Rpm),
            };
        }
        "rotation_speed" | "rotational_speed" | "drehzahl" => Quantity::RotationSpeed,
        "pressure" | "druck" => Quantity::Pressure,
        "vent" | "ventilation" => Quantity::Ventilation,
        "shade" => Quantity::Shade,
        "balance" => Quantity::Balance,
        "bass" => Quantity::Bass,
        "reverb" => Quantity::Reverb,
        _ => {
            return Hint {
                quantity: None,
                unit,
            };
        }
    };
    Hint {
        quantity: Some(quantity),
        unit,
    }
}

// Accept a complete, unambiguous "<quantity> in <unit>" summary only.
// Partial matches in prose (e.g. "excludes temperature in Celsius") are unsafe.
fn documentation(line: &str) -> Hint {
    let line = line.trim_end_matches('.').to_lowercase();
    let Some((term, unit)) = line.split_once(" in ") else {
        return Hint::default();
    };
    let unit = match unit {
        "degrees celsius" | "grad celsius" | "°c" => "celsius",
        "degrees fahrenheit" | "grad fahrenheit" | "°f" => "fahrenheit",
        "%" => "percent",
        "‰" => "permille",
        other => other,
    };
    let term = term.replace(' ', "_");
    let parsed = hint(&format!("{term}_{unit}"));
    if parsed.quantity.is_some() && parsed.unit.is_some() {
        parsed
    } else {
        Hint::default()
    }
}

impl Method {
    /// Consider exact labels and a short documentation summary. Only a
    /// direct `self.field` return may contribute field evidence.
    pub fn meaning(&self) -> Meaning {
        let name = hint(self.name);
        let field = self.direct_field.map(hint).unwrap_or_default();
        let doc = documentation(self.summary);
        let Some(combined) = name.merge(field).and_then(|h| h.merge(doc)) else {
            return Meaning {
                quantity: None,
                unit: None,
                basis: Basis::Conflict,
            };
        };
        let basis = match (name != Hint::default(), field != Hint::default()) {
            _ if doc != Hint::default() => Basis::Documentation,
            (false, false) => Basis::Unknown,
            (true, false) => Basis::Name,
            (false, true) => Basis::ReturnedField,
            (true, true) => Basis::Both,
        };
        Meaning {
            quantity: combined.quantity,
            unit: combined.unit,
            basis,
        }
    }
}

/// Host-only evidence for what a discovered writer actually changed.
/// The public channel description omits the native writer and its inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Effect {
    pub writer: &'static str,
    pub channel: &'static str,
    pub meaning: Meaning,
    /// Channel value = slope * native input + offset.
    pub slope: i128,
    pub offset: i128,
    pub accepted_probes: u32,
}

fn infer_meaning(
    reader: &Method,
    writer: &Method,
    route: crate::Route,
) -> Result<Meaning, &'static str> {
    let mut meaning = reader.meaning();
    if meaning.basis == Basis::Conflict {
        return Err("conflicting reader metadata");
    }
    let named = writer.meaning();
    if named.basis == Basis::Conflict {
        return Err("conflicting writer metadata");
    }
    let identity = Hint {
        quantity: named.quantity,
        unit: named.unit,
    };
    let input = writer
        .parameters
        .iter()
        .try_fold(identity, |prev, p| prev.merge(hint(p.name)))
        .ok_or("conflicting writer metadata")?;
    if meaning
        .quantity
        .zip(input.quantity)
        .is_some_and(|(q, r)| q != r)
    {
        return Err("writer and reader refer to different quantities");
    }
    let quantity = meaning.quantity.or(input.quantity);
    for unit in [meaning.unit, input.unit].into_iter().flatten() {
        if quantity.is_some_and(|q| !unit.supports(q)) {
            return Err("unit incompatible with quantity");
        }
    }
    if let (Some(from), Some(to)) = (input.unit, meaning.unit) {
        // An integral affine transform must agree with the declared
        // conversion at two independent points.
        for x in [0, 1] {
            if from.convert(x, to).map(i128::from)
                != Some(route.slope * i128::from(x) + route.offset)
            {
                return Err("observed scale contradicts declared units");
            }
        }
    }
    // A verified effect supplies a missing quantity. A writer's unit can
    // be carried over only for an observed identity transformation.
    let unit = if (route.slope, route.offset) == (1, 0) {
        meaning.unit.or(input.unit)
    } else {
        meaning.unit
    };
    if (quantity, unit) != (meaning.quantity, meaning.unit) {
        meaning = Meaning {
            quantity,
            unit,
            basis: Basis::VerifiedWriter,
        };
    }
    Ok(meaning)
}

impl<S: Clone> AutoApi<S> {
    /// Public descriptions are derived from current host permissions and
    /// verified effects. Numeric ranges alone never establish a meaning.
    pub fn describe(&self) -> Vec<Channel> {
        self.scope
            .methods
            .iter()
            .filter(|m| matches!(m.role, Role::Reader | Role::ReadOnly))
            .map(|m| {
                let effect = self.effects.iter().find(|e| e.channel == m.name);
                Channel {
                    name: m.name.to_owned(),
                    native_type: m.output.to_owned(),
                    revision: self.scope.revision,
                    writable: effect.is_some(),
                    meaning: effect.map_or_else(|| m.meaning(), |e| e.meaning),
                }
            })
            .collect()
    }

    /// Verified causal links for local inspection, including opaque writers.
    pub fn effects(&self) -> &[Effect] {
        &self.effects
    }

    pub(crate) fn infer_effects(&self) -> Result<Vec<Effect>, &'static str> {
        let mut effects = Vec::new();
        for method in &self.scope.methods {
            let Some(route) = self.route(method.name) else {
                continue;
            };
            let writer = self
                .scope
                .methods
                .iter()
                .find(|m| m.name == route.writer)
                .ok_or("missing writer metadata")?;
            effects.push(Effect {
                writer: route.writer,
                channel: method.name,
                meaning: infer_meaning(method, writer, route)?,
                slope: route.slope,
                offset: route.offset,
                accepted_probes: route.accepted_probes(),
            });
        }
        Ok(effects)
    }
}
