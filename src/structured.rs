//! Match structured source fields to a command and verify the resulting inputs
//! against the arguments interpreted by the target during preview.
use crate::{CommandSpec, LocalClient, Reply, Request, Shape};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LengthUnit {
    Metre,
    Millimetre,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum FieldType {
    Bool,
    Integer,
    Number,
    Text,
    Length { unit: LengthUnit, frame: String },
    List(Box<FieldType>),
    Object(BTreeMap<String, Field>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub meaning: String,
    #[serde(rename = "type")]
    pub kind: FieldType,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StructuredSource {
    pub name: String,
    pub revision: u32,
    pub meaning: String,
    pub output: FieldType,
}

/// The command's preview response must report its interpreted arguments with
/// the same shape as its input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StructuredTarget {
    pub command: CommandSpec,
    pub meaning: String,
    pub input: FieldType,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StructuredCatalog {
    pub sources: Vec<StructuredSource>,
    pub targets: Vec<StructuredTarget>,
}

#[derive(Debug)]
pub struct StructuredPreview {
    pub source: String,
    pub command: String,
    /// Three distinct argument sets as reported by the target.
    pub observations: Vec<Value>,
}

impl FieldType {
    fn shape(&self) -> Shape {
        match self {
            Self::Bool => Shape::Bool,
            Self::Integer => Shape::Integer,
            Self::Number | Self::Length { .. } => Shape::Number,
            Self::Text => Shape::Text,
            Self::List(item) => Shape::List(Box::new(item.shape())),
            Self::Object(fields) => Shape::Object(
                fields
                    .iter()
                    .map(|(key, field)| (key.clone(), field.kind.shape()))
                    .collect(),
            ),
        }
    }

    fn validate(&self) -> io::Result<()> {
        match self {
            Self::Object(fields) => {
                let mut meanings = BTreeSet::new();
                for (key, field) in fields {
                    if key.trim().is_empty() || field.meaning.trim().is_empty() {
                        return Err(io::Error::other(
                            "structured fields need a name and meaning",
                        ));
                    }
                    if !meanings.insert(&field.meaning) {
                        return Err(io::Error::other(format!(
                            "ambiguous field meaning {}",
                            field.meaning
                        )));
                    }
                    field.kind.validate()?;
                }
                Ok(())
            }
            Self::List(item) => item.validate(),
            Self::Length { frame, .. } if frame.trim().is_empty() => {
                Err(io::Error::other("length field needs a coordinate frame"))
            }
            _ => Ok(()),
        }
    }
}

enum Binding {
    Copy,
    Length(LengthUnit, LengthUnit),
    List(Box<Self>),
    Object(BTreeMap<String, Input>),
}

enum Input {
    Source { key: String, binding: Binding },
    Fixed(Value),
}

impl Binding {
    fn fields(
        source: &BTreeMap<String, Field>,
        target: &BTreeMap<String, Field>,
        fixed: &Map<String, Value>,
    ) -> io::Result<Self> {
        let mut available = fixed.clone();
        let mut bindings = BTreeMap::new();
        for (key, field) in target {
            let from = source.iter().find(|(_, src)| src.meaning == field.meaning);
            let input = match (from, available.remove(key)) {
                (Some((source_key, source_field)), None) => Input::Source {
                    key: source_key.clone(),
                    binding: Self::between(&source_field.kind, &field.kind)
                        .map_err(|error| io::Error::other(format!("field {key}: {error}")))?,
                },
                (None, Some(value)) if field.kind.shape().accepts(&value) => Input::Fixed(value),
                (None, None) => return Err(io::Error::other(format!("missing field {key}"))),
                _ => return Err(io::Error::other(format!("invalid fixed value for {key}"))),
            };
            bindings.insert(key.clone(), input);
        }
        if let Some(key) = available.keys().next() {
            return Err(io::Error::other(format!("unknown fixed field {key}")));
        }
        if !bindings
            .values()
            .any(|field| matches!(field, Input::Source { .. }))
        {
            return Err(io::Error::other("no matching source fields"));
        }
        Ok(Self::Object(bindings))
    }

    fn between(source: &FieldType, target: &FieldType) -> io::Result<Self> {
        use FieldType::{Bool, Integer, Length, List, Number, Object, Text};
        match (source, target) {
            (Bool, Bool) | (Integer, Integer | Number) | (Number, Number) | (Text, Text) => {
                Ok(Self::Copy)
            }
            (
                Length { unit: from, frame },
                Length {
                    unit: to,
                    frame: other,
                },
            ) if frame == other => Ok(if from == to {
                Self::Copy
            } else {
                Self::Length(*from, *to)
            }),
            (Length { .. }, Length { .. }) => Err(io::Error::other("coordinate frame mismatch")),
            (List(from), List(to)) => Ok(Self::List(Box::new(Self::between(from, to)?))),
            (Object(from), Object(to)) => Self::fields(from, to, &Map::new()),
            _ => Err(io::Error::other("incompatible field types")),
        }
    }

    // The source shape is checked before application. Every source key and
    // container accessed below follows from that schema and the bindings.
    fn apply(&self, value: &Value) -> io::Result<Value> {
        match self {
            Self::Copy => Ok(value.clone()),
            Self::Length(from, to) => {
                const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;
                if value.as_u64().is_some_and(|n| n > MAX_SAFE_INTEGER)
                    || value
                        .as_i64()
                        .is_some_and(|n| n.unsigned_abs() > MAX_SAFE_INTEGER)
                {
                    return Err(io::Error::other(
                        "integer coordinate exceeds conversion precision",
                    ));
                }
                let length = value.as_f64().expect("numeric source coordinate");
                let converted = match (from, to) {
                    (LengthUnit::Metre, LengthUnit::Millimetre) => length * 1000.0,
                    (LengthUnit::Millimetre, LengthUnit::Metre) => length / 1000.0,
                    _ => length,
                };
                if length != 0.0 && converted == 0.0 {
                    return Err(io::Error::other("coordinate conversion underflow"));
                }
                serde_json::Number::from_f64(converted)
                    .map(Value::Number)
                    .ok_or_else(|| io::Error::other("coordinate conversion overflow"))
            }
            Self::List(item) => value
                .as_array()
                .expect("list source")
                .iter()
                .map(|element| item.apply(element))
                .collect::<io::Result<Vec<_>>>()
                .map(Value::Array),
            Self::Object(fields) => fields
                .iter()
                .map(|(key, input)| {
                    let field = match input {
                        Input::Source { key, binding } => binding.apply(&value[key])?,
                        Input::Fixed(value) => value.clone(),
                    };
                    Ok((key.clone(), field))
                })
                .collect::<io::Result<Map<_, _>>>()
                .map(Value::Object),
        }
    }
}

fn catalog(client: &mut LocalClient) -> io::Result<StructuredCatalog> {
    let Reply::Structured(mut catalog) = client.request(Request::DescribeStructured {})? else {
        return Err(io::Error::other("structured catalog unavailable"));
    };
    catalog.sources.sort_by(|a, b| a.name.cmp(&b.name));
    catalog
        .targets
        .sort_by(|a, b| a.command.name.cmp(&b.command.name));
    Ok(catalog)
}

/// Discover one unambiguous pair, then verify three distinct mapped samples.
/// Reject changing catalogs or a preview whose interpreted arguments differ.
/// Fixed values may fill otherwise unmapped top-level arguments.
pub fn preview_structured(
    source: &mut LocalClient,
    target: &mut LocalClient,
    fixed: &Map<String, Value>,
) -> io::Result<StructuredPreview> {
    let sources = catalog(source)?;
    let targets = catalog(target)?;
    let mut pairs = sources.sources.iter().flat_map(|src| {
        targets
            .targets
            .iter()
            .filter(move |dest| !src.meaning.trim().is_empty() && src.meaning == dest.meaning)
            .map(move |dest| (src, dest))
    });
    let (src, dest) = pairs
        .next()
        .ok_or_else(|| io::Error::other("no matching structured source and command"))?;
    if pairs.next().is_some() {
        return Err(io::Error::other("ambiguous structured source or command"));
    }
    let valid_source_name = !src.name.trim().is_empty()
        && sources
            .sources
            .iter()
            .filter(|entry| entry.name == src.name)
            .count()
            == 1;
    let valid_target_name = !dest.command.name.trim().is_empty()
        && targets
            .targets
            .iter()
            .filter(|entry| entry.command.name == dest.command.name)
            .count()
            == 1;
    if !valid_source_name || !valid_target_name {
        return Err(io::Error::other(
            "invalid structured source or command name",
        ));
    }
    src.output.validate()?;
    dest.input.validate()?;
    let (FieldType::Object(outputs), FieldType::Object(inputs)) = (&src.output, &dest.input) else {
        return Err(io::Error::other(
            "structured source and command must use objects",
        ));
    };
    if dest.input.shape() != dest.command.input || dest.command.input != dest.command.output {
        return Err(io::Error::other(
            "command must report its interpreted arguments",
        ));
    }
    let binding = Binding::fields(outputs, inputs, fixed)?;
    let shape = src.output.shape();
    let mut observations = Vec::new();
    for _ in 0..10 {
        let Reply::StructuredValue(value) = source.request(Request::ReadStructured {
            name: src.name.clone(),
            revision: src.revision,
        })?
        else {
            return Err(io::Error::other("structured source read rejected"));
        };
        if !shape.accepts(&value) {
            return Err(io::Error::other(
                "structured source value differs from schema",
            ));
        }
        let args = binding.apply(&value)?;
        if observations.contains(&args) {
            continue;
        }
        let interpreted = target.preview_command(&dest.command, &args)?;
        if interpreted != args {
            return Err(io::Error::other("target interpreted different arguments"));
        }
        if catalog(source)? != sources || catalog(target)? != targets {
            return Err(io::Error::other(
                "structured catalog changed during preview",
            ));
        }
        observations.push(interpreted);
        if observations.len() == 3 {
            return Ok(StructuredPreview {
                source: src.name.clone(),
                command: dest.command.name.clone(),
                observations,
            });
        }
    }
    Err(io::Error::other("too few distinct structured observations"))
}
