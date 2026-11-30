use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

/// Stack-allocated 2-character ASCII country code (ISO 3166-1 alpha-2 or GeoIP code such as `EU`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
#[repr(transparent)]
pub struct CountryCode([u8; 2]);

#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
#[error("invalid country code: expected 2 ASCII alphanumeric characters")]
pub struct ParseCountryCodeError;

impl CountryCode {
    /// Parses a 2-byte array of ASCII alphanumeric characters, normalizing to uppercase.
    pub const fn from_bytes(bytes: [u8; 2]) -> Option<Self> {
        if bytes[0].is_ascii_alphanumeric() && bytes[1].is_ascii_alphanumeric() {
            Some(Self([
                bytes[0].to_ascii_uppercase(),
                bytes[1].to_ascii_uppercase(),
            ]))
        } else {
            None
        }
    }

    /// Parses a 2-character ASCII country code, normalizing lowercase letters to uppercase.
    pub fn parse(raw: &str) -> Option<Self> {
        let bytes: [u8; 2] = raw.as_bytes().try_into().ok()?;
        Self::from_bytes(bytes)
    }

    /// Returns the uppercase 2-character ASCII code without heap allocation.
    pub fn as_str(&self) -> &str {
        // Invariant: `from_bytes` guarantees both bytes are ASCII alphanumeric.
        std::str::from_utf8(&self.0).expect("CountryCode always contains valid ASCII")
    }
}

impl AsRef<str> for CountryCode {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for CountryCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for CountryCode {
    type Err = ParseCountryCodeError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s).ok_or(ParseCountryCodeError)
    }
}

impl Serialize for CountryCode {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for CountryCode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct CountryCodeVisitor;

        impl de::Visitor<'_> for CountryCodeVisitor {
            type Value = CountryCode;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a 2-character ASCII country code")
            }

            fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                CountryCode::parse(v)
                    .ok_or_else(|| E::invalid_value(de::Unexpected::Str(v), &self))
            }
        }

        deserializer.deserialize_str(CountryCodeVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stack_size_and_parsing() {
        assert_eq!(std::mem::size_of::<CountryCode>(), 2);
        assert_eq!(CountryCode::parse("fr").unwrap().as_str(), "FR");
        assert_eq!(CountryCode::parse("US").unwrap().to_string(), "US");
        assert_eq!(CountryCode::parse("a1").unwrap().as_str(), "A1");

        assert!(CountryCode::parse("").is_none());
        assert!(CountryCode::parse("F").is_none());
        assert!(CountryCode::parse("FRA").is_none());
        assert!(CountryCode::parse("F!").is_none());
        assert!(CountryCode::parse("fr ").is_none());
        assert!(CountryCode::parse("🇫🇷").is_none());
    }

    #[test]
    fn serde_roundtrip() {
        let code: CountryCode = "de".parse().unwrap();
        let json = serde_json::to_string(&code).unwrap();
        assert_eq!(json, "\"DE\"");

        let parsed: CountryCode = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, code);

        assert!(serde_json::from_str::<CountryCode>("\"USA\"").is_err());
    }
}
