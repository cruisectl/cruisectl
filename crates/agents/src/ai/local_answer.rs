//! What Ollama says about its models.
//!
//! An answer can be long, and another program could listen at Ollama's port. So only what
//! is needed is kept in memory, and the rest is skipped.

use std::fmt;
use std::marker::PhantomData;

use serde::Deserialize;
use serde::de::value::MapAccessDeserializer;
use serde::de::{Deserializer, Error, IgnoredAny, MapAccess, SeqAccess, Visitor};

/// How many entries of a list are kept. No model has as many abilities, and nobody runs
/// as many models.
pub(super) const MOST_KEPT: usize = 1000;

/// What it says about one model.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Shown {
    pub error: Plain,
    pub remote_host: Plain,
    pub remote_model: Plain,
    pub details: Option<Object<Details>>,
    pub capabilities: Option<First<Plain>>,
    pub model_info: Option<Info>,
    pub parameters: Plain,
    pub serving_context_length: Plain,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Details {
    pub format: Plain,
}

/// Which models it runs now.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Running {
    pub models: Option<First<Object<Process>>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Process {
    pub model: Plain,
    pub context_length: Plain,
}

impl Shown {
    /// How many tokens the settings of the model itself give it.
    pub fn own_tokens(&self) -> Option<u64> {
        let mut lines = self.parameters.text()?.lines();
        let tokens = lines.find_map(|line| {
            let (name, value) = line.trim().split_once(char::is_whitespace)?;
            (name == "num_ctx").then(|| value.trim())
        });
        tokens?.parse().ok().filter(|tokens| *tokens > 0)
    }
}

/// A value without others in it.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) enum Plain {
    #[default]
    Nothing,
    Text(String),
    Count(u64),
    /// Anything that isn't expected.
    Other,
}

impl Plain {
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    /// Zero stands for something that Ollama doesn't know.
    pub fn count(&self) -> Option<u64> {
        match self {
            Self::Count(count) if *count > 0 => Some(*count),
            _ => None,
        }
    }

    /// Also a text without anything in it, as Ollama means it.
    pub fn is_nothing(&self) -> bool {
        matches!(self, Self::Nothing) || self.text() == Some("")
    }
}

impl<'de> Deserialize<'de> for Plain {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Read;

        impl<'de> Visitor<'de> for Read {
            type Value = Plain;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a value")
            }

            fn visit_unit<E: Error>(self) -> Result<Plain, E> {
                Ok(Plain::Nothing)
            }

            fn visit_str<E: Error>(self, text: &str) -> Result<Plain, E> {
                Ok(Plain::Text(text.into()))
            }

            fn visit_u64<E: Error>(self, count: u64) -> Result<Plain, E> {
                Ok(Plain::Count(count))
            }

            fn visit_i64<E: Error>(self, _: i64) -> Result<Plain, E> {
                Ok(Plain::Other)
            }

            fn visit_f64<E: Error>(self, _: f64) -> Result<Plain, E> {
                Ok(Plain::Other)
            }

            fn visit_bool<E: Error>(self, _: bool) -> Result<Plain, E> {
                Ok(Plain::Other)
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut from: A) -> Result<Plain, A::Error> {
                while from.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Plain::Other)
            }

            fn visit_map<A: MapAccess<'de>>(self, mut from: A) -> Result<Plain, A::Error> {
                while from.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(Plain::Other)
            }
        }

        from.deserialize_any(Read)
    }
}

/// Only an object. Without this, a list would be taken for one with its fields in order.
pub(super) struct Object<T>(pub T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Read<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for Read<T> {
            type Value = Object<T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, from: A) -> Result<Object<T>, A::Error> {
                T::deserialize(MapAccessDeserializer::new(from)).map(Object)
            }
        }

        from.deserialize_map(Read(PhantomData))
    }
}

/// The first entries of a list.
pub(super) struct First<T>(pub Vec<T>);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for First<T> {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Read<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for Read<T> {
            type Value = First<T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a list")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut from: A) -> Result<First<T>, A::Error> {
                let mut first = Vec::new();
                while first.len() < MOST_KEPT {
                    let Some(entry) = from.next_element()? else {
                        return Ok(First(first));
                    };
                    first.push(entry);
                }
                while from.next_element::<IgnoredAny>()?.is_some() {}
                Ok(First(first))
            }
        }

        from.deserialize_seq(Read(PhantomData))
    }
}

/// The facts about a model that have to do with how good it is as an agent.
#[derive(Default)]
pub(super) struct Info {
    architecture: Plain,
    parameters: Plain,
    /// By the name of the fact, which begins with an architecture.
    counts: Vec<(String, Plain)>,
}

impl Info {
    const LENGTH: &str = ".context_length";

    /// How many tokens the model can keep in mind at most.
    pub fn most_tokens(&self) -> Option<u64> {
        let architecture = self.architecture.text()?;
        let is_it = |name: &str| name.strip_suffix(Self::LENGTH) == Some(architecture);
        self.counts.iter().find(|(name, _)| is_it(name))?.1.count()
    }

    /// How many numbers the model has learned, which says how big it is.
    pub fn parameters(&self) -> Option<u64> {
        self.parameters.count()
    }
}

impl<'de> Deserialize<'de> for Info {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Read;

        impl<'de> Visitor<'de> for Read {
            type Value = Info;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("facts about a model")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut from: A) -> Result<Info, A::Error> {
                let mut info = Info::default();
                while let Some(name) = from.next_key::<String>()? {
                    if name == "general.architecture" {
                        info.architecture = from.next_value()?;
                    } else if name == "general.parameter_count" {
                        info.parameters = from.next_value()?;
                    } else if name.ends_with(Info::LENGTH) && info.counts.len() < MOST_KEPT {
                        info.counts.push((name, from.next_value()?));
                    } else {
                        from.next_value::<IgnoredAny>()?;
                    }
                }
                Ok(info)
            }
        }

        from.deserialize_map(Read)
    }
}
