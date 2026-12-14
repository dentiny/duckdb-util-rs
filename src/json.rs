//! Serde deserialization helpers for `DuckDB` `-json` query output.
//!
//! `DuckDB`'s JSON output mode encodes `BIGINT`, `UBIGINT`, and `HUGEINT` columns as JSON
//! strings in some versions/queries (for example `"42"` instead of `42`) to preserve 64-bit
//! integer precision for JavaScript consumers. The helpers in this module accept either a
//! JSON integer or a base-10 string representation.

use std::fmt;

use serde::de::{self, Deserializer, Visitor};

/// Deserialize a `u64` from either a JSON unsigned integer or a base-10 string.
///
/// # Errors
///
/// Returns a deserialization error if the value is neither a valid `u64` nor a base-10 string
/// representing one.
pub fn u64_or_str<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: Deserializer<'de>,
{
    struct U64OrStrVisitor;

    impl Visitor<'_> for U64OrStrVisitor {
        type Value = u64;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a u64 integer or base-10 string")
        }

        fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
            Ok(v)
        }

        fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
            u64::try_from(v).map_err(|_| E::custom(format!("negative integer {v} for u64")))
        }

        fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
            v.trim().parse::<u64>().map_err(E::custom)
        }
    }

    deserializer.deserialize_any(U64OrStrVisitor)
}

/// Deserialize an `i64` from either a JSON integer or a base-10 string.
///
/// # Errors
///
/// Returns a deserialization error if the value is neither a valid `i64` nor a base-10 string
/// representing one.
pub fn i64_or_str<'de, D>(deserializer: D) -> Result<i64, D::Error>
where
    D: Deserializer<'de>,
{
    struct I64OrStrVisitor;

    impl Visitor<'_> for I64OrStrVisitor {
        type Value = i64;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an i64 integer or base-10 string")
        }

        fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
            Ok(v)
        }

        fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
            i64::try_from(v).map_err(|_| E::custom(format!("integer {v} out of range for i64")))
        }

        fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
            v.trim().parse::<i64>().map_err(E::custom)
        }
    }

    deserializer.deserialize_any(I64OrStrVisitor)
}

/// Deserialize an `Option<u64>` from `null`, a JSON unsigned integer, or a base-10 string.
///
/// # Errors
///
/// Returns a deserialization error if a non-null value is neither a valid `u64` nor a base-10
/// string representing one.
pub fn option_u64_or_str<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
{
    struct OptU64OrStrVisitor;

    impl<'de> Visitor<'de> for OptU64OrStrVisitor {
        type Value = Option<u64>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("null, a u64 integer, or a base-10 string")
        }

        fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_some<D2: Deserializer<'de>>(
            self,
            deserializer: D2,
        ) -> Result<Self::Value, D2::Error> {
            u64_or_str(deserializer).map(Some)
        }
    }

    deserializer.deserialize_option(OptU64OrStrVisitor)
}

/// Deserialize an `Option<i64>` from `null`, a JSON integer, or a base-10 string.
///
/// # Errors
///
/// Returns a deserialization error if a non-null value is neither a valid `i64` nor a base-10
/// string representing one.
pub fn option_i64_or_str<'de, D>(deserializer: D) -> Result<Option<i64>, D::Error>
where
    D: Deserializer<'de>,
{
    struct OptI64OrStrVisitor;

    impl<'de> Visitor<'de> for OptI64OrStrVisitor {
        type Value = Option<i64>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("null, an i64 integer, or a base-10 string")
        }

        fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_some<D2: Deserializer<'de>>(
            self,
            deserializer: D2,
        ) -> Result<Self::Value, D2::Error> {
            i64_or_str(deserializer).map(Some)
        }
    }

    deserializer.deserialize_option(OptI64OrStrVisitor)
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    #[derive(Debug, Deserialize, PartialEq, Eq)]
    struct Row {
        #[serde(deserialize_with = "crate::json::u64_or_str")]
        u: u64,
        #[serde(deserialize_with = "crate::json::i64_or_str")]
        i: i64,
        #[serde(default, deserialize_with = "crate::json::option_u64_or_str")]
        opt_u: Option<u64>,
        #[serde(default, deserialize_with = "crate::json::option_i64_or_str")]
        opt_i: Option<i64>,
    }

    #[test]
    fn deserializes_integers_strings_and_nulls() {
        let from_nums: Row =
            serde_json::from_str(r#"{"u": 42, "i": -7, "opt_u": 9, "opt_i": -3}"#).unwrap();
        assert_eq!(
            from_nums,
            Row {
                u: 42,
                i: -7,
                opt_u: Some(9),
                opt_i: Some(-3),
            }
        );

        let from_strs: Row = serde_json::from_str(
            r#"{"u": "18446744073709551615", "i": "-9223372036854775808", "opt_u": "12", "opt_i": "-1"}"#,
        )
        .unwrap();
        assert_eq!(
            from_strs,
            Row {
                u: u64::MAX,
                i: i64::MIN,
                opt_u: Some(12),
                opt_i: Some(-1),
            }
        );

        let with_nulls: Row =
            serde_json::from_str(r#"{"u": "0", "i": 0, "opt_u": null, "opt_i": null}"#).unwrap();
        assert_eq!(
            with_nulls,
            Row {
                u: 0,
                i: 0,
                opt_u: None,
                opt_i: None,
            }
        );

        let missing_opts: Row = serde_json::from_str(r#"{"u": 1, "i": 2}"#).unwrap();
        assert_eq!(missing_opts.opt_u, None);
        assert_eq!(missing_opts.opt_i, None);
    }

    #[test]
    fn rejects_invalid_values() {
        assert!(serde_json::from_str::<Row>(r#"{"u": -1, "i": 0}"#).is_err());
        assert!(serde_json::from_str::<Row>(r#"{"u": "abc", "i": 0}"#).is_err());
        assert!(
            serde_json::from_str::<Row>(r#"{"u": 0, "i": "99999999999999999999999"}"#).is_err()
        );
    }
}
