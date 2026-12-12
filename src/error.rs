//! Error types for `duckdb-util`.

use std::fmt;

/// Result type returned by `duckdb-util` builders and validators.
pub type Result<T> = std::result::Result<T, Error>;

/// Errors produced when validating or rendering `DuckDB` configuration and SQL.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error {
    /// Caller supplied an invalid configuration value.
    InvalidConfig(String),
}

impl Error {
    /// Construct an [`Error::InvalidConfig`].
    #[must_use]
    pub fn invalid_config(message: impl Into<String>) -> Self {
        Self::InvalidConfig(message.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfig(message) => write!(f, "invalid configuration: {message}"),
        }
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn displays_invalid_config_error() {
        let err = Error::invalid_config("bucket must not be empty");
        assert_eq!(
            err.to_string(),
            "invalid configuration: bucket must not be empty"
        );
    }
}
