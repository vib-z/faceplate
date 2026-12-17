//! Reject duplicate keys before a JSON decoder can silently choose one signal.
use anyhow::{Result, ensure};
use serde::Serialize;
use serde::de::{self, Deserialize, Deserializer, MapAccess, Visitor};
use std::collections::BTreeMap;
use std::fmt;

#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum Signals {
    Number(u64),
    Group(BTreeMap<String, Signals>),
}

pub(super) const MAX_VALUE: u64 = 9_007_199_254_740_991;

struct ReadSignals;

impl<'de> Visitor<'de> for ReadSignals {
    type Value = Signals;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("nested counters")
    }
    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Signals, E> {
        if v > MAX_VALUE {
            return Err(E::custom("counter out of range"));
        }
        Ok(Signals::Number(v))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Signals, A::Error> {
        let mut fields = BTreeMap::new();
        while let Some(key) = map.next_key::<String>()? {
            if key.is_empty()
                || key.len() > 48
                || !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                || fields.contains_key(&key)
                || fields.len() >= 512
            {
                return Err(de::Error::custom("invalid, duplicate or excess key"));
            }
            fields.insert(key, map.next_value()?);
        }
        if fields.is_empty() {
            return Err(de::Error::custom("empty sample group"));
        }
        Ok(Signals::Group(fields))
    }
}

impl<'de> Deserialize<'de> for Signals {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(ReadSignals)
    }
}

impl Signals {
    pub(super) fn flatten(&self) -> Result<BTreeMap<String, u64>> {
        let mut fields = BTreeMap::new();
        self.walk(&mut fields, "", 0)?;
        Ok(fields)
    }

    fn walk(&self, fields: &mut BTreeMap<String, u64>, prefix: &str, depth: usize) -> Result<()> {
        ensure!(depth <= 8, "use at most eight levels of fields");
        match self {
            Self::Number(n) => {
                ensure!(
                    depth > 0 && fields.len() < 512,
                    "each sample must contain 1 to 512 numeric fields"
                );
                fields.insert(prefix.to_owned(), *n);
            }
            Self::Group(group) => {
                for (key, item) in group {
                    let path = if prefix.is_empty() {
                        key.clone()
                    } else {
                        format!("{prefix}.{key}")
                    };
                    item.walk(fields, &path, depth + 1)?;
                }
            }
        }
        Ok(())
    }
}
