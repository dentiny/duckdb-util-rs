//! Zero-dependency, connection-agnostic `DuckDB` SQL and configuration utilities.

pub mod error;
pub mod sql;

pub use error::{Error, Result};
pub use sql::{
    quote_ident, quote_path, quote_str, sql_literal, validate_no_control_chars, validate_non_empty,
};
