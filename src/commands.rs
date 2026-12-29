//! Explicit, schema-checked calls independent of learned integer channels.
use crate::{LocalClient, Reply, Request};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Bool,
    Integer,
    Number,
    Text,
    List(Box<Shape>),
    Object(BTreeMap<String, Shape>),
}

impl Shape {
    pub fn accepts(&self, value: &Value) -> bool {
        match self {
            Self::Bool => value.is_boolean(),
            Self::Integer => value.is_i64(),
            Self::Number => value.is_number(),
            Self::Text => value.is_string(),
            Self::List(item) => value
                .as_array()
                .is_some_and(|a| a.iter().all(|v| item.accepts(v))),
            Self::Object(fields) => value.as_object().is_some_and(|obj| {
                obj.len() == fields.len()
                    && fields
                        .iter()
                        .all(|(k, s)| obj.get(k).is_some_and(|v| s.accepts(v)))
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandSpec {
    pub name: String,
    pub revision: u32,
    pub input: Shape,
    pub output: Shape,
}

impl LocalClient {
    pub fn commands(&mut self) -> io::Result<Vec<CommandSpec>> {
        let Reply::Commands(list) = self.request(Request::Commands {})? else {
            return Err(io::Error::other("command inventory unavailable"));
        };
        let mut names = BTreeSet::new();
        if list
            .iter()
            .any(|c| c.name.trim().is_empty() || !names.insert(&c.name))
        {
            return Err(io::Error::other("invalid command inventory"));
        }
        Ok(list)
    }

    fn call_checked(
        &mut self,
        spec: &CommandSpec,
        args: &Value,
        execute: bool,
    ) -> io::Result<Value> {
        if !spec.input.accepts(args) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "command input mismatch",
            ));
        }
        let reply = self.request(Request::Call {
            command: spec.clone(),
            args: args.clone(),
            execute,
        })?;
        match reply {
            Reply::Result { executed, value }
                if executed == execute && spec.output.accepts(&value) =>
            {
                Ok(value)
            }
            Reply::Error(reason) => Err(io::Error::other(reason)),
            _ => Err(io::Error::other("command response mismatch")),
        }
    }

    pub fn preview_command(&mut self, spec: &CommandSpec, args: &Value) -> io::Result<Value> {
        self.call_checked(spec, args, false)
    }

    /// Preview first. An error after execution cannot undo side effects.
    pub fn execute_command(&mut self, spec: &CommandSpec, args: &Value) -> io::Result<Value> {
        self.preview_command(spec, args)?;
        if !self.commands()?.contains(spec) {
            return Err(io::Error::other("command changed after preview"));
        }
        self.call_checked(spec, args, true)
    }
}
