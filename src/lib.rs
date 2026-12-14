//! Zero-dependency, connection-agnostic `DuckDB` SQL and configuration utilities.

pub mod attach;
pub mod cache_httpfs;
pub mod error;
pub mod extension;
#[cfg(feature = "serde")]
pub mod json;
pub mod object_fs;
pub mod quack;
pub mod secret;
pub mod sql;

pub use attach::{DEFAULT_REMOTE_ATTACH_ALIAS, RemoteAttachConfig};
pub use cache_httpfs::CachePolicy;
pub use error::{Error, Result};
pub use extension::{
    ExtensionInstallMode, ExtensionSource, ExtensionSpec, install_and_load_sql,
    validate_extension_name,
};
pub use object_fs::{DEFAULT_ATTACH_ALIAS, ObjectFsBackend, ObjectStorageMount, ObjfsCacheConfig};
pub use quack::{QuackAttachConfig, QuackServeConfig, QuackServeInfo};
pub use secret::{DuckDbSecret, S3Credentials, S3SecretConfig, S3UrlStyle, parse_endpoint};
pub use sql::{
    quote_ident, quote_path, quote_str, sql_literal, validate_no_control_chars, validate_non_empty,
};
