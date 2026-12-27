//! What a question to a local model may have in it.
//!
//! It is checked and written anew in one go, value by value. As a tree in memory, a
//! question could take a hundred times as much as its text, and any program in the
//! sandbox can ask one. What is written keeps the order of the names, since the model
//! reads the tools in that order.

use std::fmt;

use serde::de::{DeserializeSeed, Error, MapAccess, SeqAccess, Visitor};
use serde_json::to_writer;

use super::request::is_plain;

/// What a value has to be. The server ignores most names that it doesn't know, but a newer
/// one could know more, so each name is in here or refused. Only
/// inside of a [`Shape::Free`] any name can be.
#[derive(Clone, Copy)]
enum Shape {
    /// It is for the model or says how it answers, such as the form of a tool. Of the names
    /// in it, only [`REFERENCES`] are looked at.
    Free,
    /// A text or nothing.
    Text,
    /// The name of the one model.
    Model,
    /// One of these words.
    Word(&'static [&'static str]),
    Nothing,
    List(&'static Shape),
    /// The first one if it is a text or nothing, else the second one.
    Either(&'static Shape, &'static Shape),
    Object(&'static [Field]),
    /// Where the rest of a form is. In the form itself, or it isn't one.
    Reference,
}

/// These say in a form where the rest of it is, which could be an address.
const REFERENCES: [&str; 3] = ["$ref", "$dynamicRef", "$recursiveRef"];

#[derive(Clone, Copy)]
struct Field {
    name: &'static str,
    shape: Shape,
    is_needed: bool,
}

const fn may(name: &'static str, shape: Shape) -> Field {
    Field {
        name,
        shape,
        is_needed: false,
    }
}

const fn must(name: &'static str, shape: Shape) -> Field {
    Field {
        name,
        shape,
        is_needed: true,
    }
}

const QUESTION: Shape = Shape::Object(&[
    must("model", Shape::Model),
    must("messages", Shape::List(&MESSAGE)),
    may("tools", Shape::Either(&Shape::Nothing, &Shape::List(&TOOL))),
    may(
        "tool_choice",
        Shape::Either(&Shape::Word(&["auto", "none", "required"]), &CHOICE),
    ),
    may("parallel_tool_calls", Shape::Free),
    may("response_format", Shape::Free),
    may("stream", Shape::Free),
    may("stream_options", Shape::Free),
    may("max_tokens", Shape::Free),
    may("max_completion_tokens", Shape::Free),
    may("temperature", Shape::Free),
    may("top_p", Shape::Free),
    may("frequency_penalty", Shape::Free),
    may("presence_penalty", Shape::Free),
    may("seed", Shape::Free),
    may("stop", Shape::Free),
    may("reasoning", Shape::Free),
    may("reasoning_effort", Shape::Free),
]);

/// Only with text. A server could load a picture from an address.
const MESSAGE: Shape = Shape::Object(&[
    must("role", Shape::Text),
    may("content", Shape::Either(&Shape::Text, &Shape::List(&PART))),
    may("name", Shape::Text),
    may("reasoning", Shape::Text),
    may("reasoning_content", Shape::Text),
    may("tool_call_id", Shape::Text),
    may(
        "tool_calls",
        Shape::Either(&Shape::Nothing, &Shape::List(&CALL)),
    ),
]);

const PART: Shape = Shape::Object(&[
    must("type", Shape::Word(&["text"])),
    must("text", Shape::Text),
]);

/// Something that the program does itself.
const FUNCTION: Shape = Shape::Word(&["function"]);

const CALL: Shape = Shape::Object(&[
    may("index", Shape::Free),
    may("id", Shape::Text),
    must("type", FUNCTION),
    must(
        "function",
        Shape::Object(&[must("name", Shape::Text), may("arguments", Shape::Text)]),
    ),
]);

/// One that the program runs itself, in the sandbox. A server could have some of its own,
/// such as a search on the web.
const TOOL: Shape = Shape::Object(&[
    must("type", FUNCTION),
    must(
        "function",
        Shape::Object(&[
            must("name", Shape::Text),
            may("description", Shape::Text),
            may("parameters", Shape::Free),
            may("strict", Shape::Free),
        ]),
    ),
]);

const CHOICE: Shape = Shape::Object(&[
    must("type", FUNCTION),
    must("function", Shape::Object(&[must("name", Shape::Text)])),
]);

/// Why it isn't a question that may be asked.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum No {
    /// It is for this one. The name can be anything.
    OtherModel(String),
    /// Safe to show.
    Because(String),
}

/// The same question in our own writing, if it is one for this model.
pub(super) fn rewrite(question: &[u8], model: &str) -> Result<Vec<u8>, No> {
    let mut to = To {
        out: Vec::with_capacity(question.len()),
        model,
        at: None,
        no: None,
    };
    let mut from = serde_json::Deserializer::from_slice(question);
    let value = Value {
        shape: QUESTION,
        to: &mut to,
    };
    let read = value.deserialize(&mut from).and_then(|()| from.end());
    if read.is_ok() {
        return Ok(to.out);
    }
    let no_json = || No::Because("it isn't one valid JSON object".into());
    Err(to.no.unwrap_or_else(no_json))
}

/// Where it is written.
struct To<'a> {
    out: Vec<u8>,
    model: &'a str,
    /// The last known name before the value that is read.
    at: Option<&'static str>,
    no: Option<No>,
}

impl To<'_> {
    fn write<E: Error>(&mut self, value: impl serde::Serialize) -> Result<(), E> {
        to_writer(&mut self.out, &value).map_err(E::custom)
    }

    /// The error only ends the reading. What counts is kept here.
    fn refuse<E: Error>(&mut self, no: No) -> E {
        self.no = Some(no);
        E::custom("refused")
    }

    fn because<E: Error>(&mut self, why: String) -> E {
        self.refuse(No::Because(why))
    }

    fn unexpected<E: Error>(&mut self) -> E {
        match self.at {
            Some(at) => self.because(format!("it had an unexpected value for {at} in it")),
            None => E::custom("not an object"),
        }
    }
}

/// One value on its way.
struct Value<'a, 'b> {
    shape: Shape,
    to: &'a mut To<'b>,
}

impl Value<'_, '_> {
    /// What it has to be as a text or nothing.
    fn short(&self) -> Shape {
        match self.shape {
            Shape::Either(short, _) => *short,
            shape => shape,
        }
    }

    /// What it has to be as a list or an object.
    fn long(&self) -> Shape {
        match self.shape {
            Shape::Either(_, long) => *long,
            shape => shape,
        }
    }

    /// For what has no text and no other values in it.
    fn plain<E: Error>(self, value: impl serde::Serialize) -> Result<(), E> {
        match self.shape {
            Shape::Free | Shape::Reference => self.to.write(value),
            _ => Err(self.to.unexpected()),
        }
    }
}

impl<'de> DeserializeSeed<'de> for Value<'_, '_> {
    type Value = ();

    fn deserialize<D: serde::Deserializer<'de>>(self, from: D) -> Result<(), D::Error> {
        from.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Value<'_, '_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a question to a model")
    }

    fn visit_bool<E: Error>(self, value: bool) -> Result<(), E> {
        self.plain(value)
    }

    fn visit_i64<E: Error>(self, value: i64) -> Result<(), E> {
        self.plain(value)
    }

    fn visit_u64<E: Error>(self, value: u64) -> Result<(), E> {
        self.plain(value)
    }

    fn visit_f64<E: Error>(self, value: f64) -> Result<(), E> {
        self.plain(value)
    }

    fn visit_unit<E: Error>(self) -> Result<(), E> {
        match self.short() {
            Shape::Text | Shape::Nothing => self.to.write(()),
            _ => self.plain(()),
        }
    }

    fn visit_str<E: Error>(self, text: &str) -> Result<(), E> {
        let is_right = match self.short() {
            Shape::Model if text != self.to.model => {
                return Err(self.to.refuse(No::OtherModel(text.into())));
            }
            Shape::Free | Shape::Text | Shape::Model => true,
            Shape::Word(words) => words.contains(&text),
            Shape::Reference => text.starts_with('#'),
            Shape::Nothing | Shape::List(_) | Shape::Object(_) | Shape::Either(..) => false,
        };
        if !is_right {
            return Err(self.to.unexpected());
        }
        self.to.write(text)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut from: A) -> Result<(), A::Error> {
        let shape = match self.long() {
            Shape::Free | Shape::Reference => Shape::Free,
            Shape::List(shape) => *shape,
            _ => return Err(self.to.unexpected()),
        };
        let to = self.to;
        to.out.push(b'[');
        let mut is_first = true;
        loop {
            // Whether there is another one is only known afterwards.
            let before = to.out.len();
            if !is_first {
                to.out.push(b',');
            }
            if from.next_element_seed(Value { shape, to })?.is_none() {
                to.out.truncate(before);
                break;
            }
            is_first = false;
        }
        to.out.push(b']');
        Ok(())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut from: A) -> Result<(), A::Error> {
        let fields = match self.long() {
            Shape::Free | Shape::Reference => None,
            Shape::Object(fields) => Some(fields),
            _ => return Err(self.to.unexpected()),
        };
        let to = self.to;
        // One bit for each known name that was there.
        let mut seen = 0_u32;
        to.out.push(b'{');
        let mut is_first = true;
        while let Some(name) = from.next_key::<String>()? {
            let shape = match fields {
                None if REFERENCES.contains(&name.as_str()) => Shape::Reference,
                None => Shape::Free,
                // Also another spelling of a known name is refused. Servers can take both
                // for the same.
                Some(fields) => {
                    let Some(index) = fields.iter().position(|field| field.name == name) else {
                        let name = if is_plain(&name) {
                            &name
                        } else {
                            "a strange name"
                        };
                        return Err(to.because(format!("it had {name} in it")));
                    };
                    if seen & (1 << index) != 0 {
                        return Err(to.because(format!("it had {name} in it twice")));
                    }
                    seen |= 1 << index;
                    to.at = Some(fields[index].name);
                    fields[index].shape
                }
            };
            if !is_first {
                to.out.push(b',');
            }
            is_first = false;
            to.write(&name)?;
            to.out.push(b':');
            from.next_value_seed(Value { shape, to })?;
        }
        to.out.push(b'}');
        for (index, field) in fields.into_iter().flatten().enumerate() {
            if field.is_needed && seen & (1 << index) == 0 {
                return Err(to.because(format!("it had no {} in it", field.name)));
            }
        }
        Ok(())
    }
}
