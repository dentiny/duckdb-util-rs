//! Zero-dependency, connection-agnostic `DuckDB` SQL and configuration utilities.

pub mod error;
pub mod extension;
pub mod secret;
pub mod sql;

pub use error::{Error, Result};
pub use extension::{
    ExtensionInstallMode, ExtensionSource, ExtensionSpec, install_and_load_sql,
    validate_extension_name,
};
pub use secret::{
    DuckDbSecret, ObjectStoreSecret, S3Credentials, S3SecretConfig, S3UrlStyle, parse_endpoint,
};
pub use sql::{
    quote_ident, quote_path, quote_str, sql_literal, validate_no_control_chars, validate_non_empty,
};
