//! `DuckDB` `ATTACH` / `DETACH` SQL builders.

use std::fmt::{self, Write as _};

use crate::{
    error::{Error, Result},
    sql::{quote_ident, quote_str, sql_literal, validate_no_control_chars, validate_non_empty},
};

/// Default catalog alias used when attaching an external database via [`RemoteAttachConfig`].
pub const DEFAULT_REMOTE_ATTACH_ALIAS: &str = "source_database";

/// Option keys rendered by dedicated [`AttachConfig`] setters.
const RESERVED_OPTION_KEYS: [&str; 3] = ["READ_ONLY", "READ_WRITE", "TYPE"];

/// A `DuckDB` `ATTACH '<location>' AS <alias> (<options>)` statement.
///
/// `location` is anything `ATTACH` accepts: a local path, an `http(s)://` or `s3://`
/// URL, or a connection string for a storage extension selected with [`Self::db_type`].
#[derive(Clone, Eq, PartialEq)]
pub struct AttachConfig {
    /// Database location passed to `ATTACH`.
    pub location: String,
    /// Catalog alias in `ATTACH ... AS <alias>`.
    pub alias: String,
    /// `Some(true)` renders `READ_ONLY`, `Some(false)` renders `READ_WRITE`, and
    /// `None` leaves the access mode to `DuckDB` (which follows the database instance).
    pub read_only: Option<bool>,
    /// Storage type rendered as `TYPE '<db_type>'` (e.g. `sqlite`, `postgres`).
    pub db_type: Option<String>,
    /// Additional `KEY 'value'` options, rendered in insertion order.
    pub options: Vec<(String, String)>,
    /// Run `USE <alias>;` after attaching.
    pub use_catalog: bool,
}

impl AttachConfig {
    /// Attach `location` as `alias` with `DuckDB`'s default options.
    #[must_use]
    pub fn new(location: impl Into<String>, alias: impl Into<String>) -> Self {
        Self {
            location: location.into(),
            alias: alias.into(),
            read_only: None,
            db_type: None,
            options: Vec::new(),
            use_catalog: false,
        }
    }

    /// Attach in `READ_ONLY` (`true`) or `READ_WRITE` (`false`) mode.
    #[must_use]
    pub const fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = Some(read_only);
        self
    }

    /// Set the storage `TYPE` (e.g. `sqlite`, `postgres`).
    #[must_use]
    pub fn db_type(mut self, db_type: impl Into<String>) -> Self {
        self.db_type = Some(db_type.into());
        self
    }

    /// Append a `KEY 'value'` option (e.g. `BLOCK_SIZE`, `STORAGE_VERSION`).
    #[must_use]
    pub fn option(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.options.push((key.into(), value.into()));
        self
    }

    /// Toggle whether `USE <alias>;` is executed after `ATTACH`.
    #[must_use]
    pub const fn use_catalog(mut self, use_catalog: bool) -> Self {
        self.use_catalog = use_catalog;
        self
    }

    /// Validate the location, alias, type, and option keys and values.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidConfig`] if `location` or `alias` is blank, any field
    /// contains control characters, `db_type` or an option key is not a plain
    /// identifier, or an option key is reserved for a dedicated setter.
    pub fn validate(&self) -> Result<()> {
        validate_non_empty(&self.location, "attach location")?;
        validate_non_empty(&self.alias, "attach alias")?;
        if let Some(db_type) = &self.db_type {
            validate_word(db_type, "attach type")?;
        }
        for (key, value) in &self.options {
            validate_word(key, "attach option key")?;
            if RESERVED_OPTION_KEYS
                .iter()
                .any(|reserved| key.eq_ignore_ascii_case(reserved))
            {
                return Err(Error::invalid_config(format!(
                    "attach option {key} must be set with its dedicated setter"
                )));
            }
            validate_no_control_chars(value, "attach option value")?;
        }
        Ok(())
    }

    /// Render the `ATTACH` (and optional `USE`) SQL statements.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidConfig`] if [`Self::validate`] fails.
    pub fn attach_sql(&self) -> Result<String> {
        self.validate()?;
        let mut options = Vec::new();
        match self.read_only {
            Some(true) => options.push("READ_ONLY".to_owned()),
            Some(false) => options.push("READ_WRITE".to_owned()),
            None => {}
        }
        if let Some(db_type) = &self.db_type {
            options.push(format!("TYPE {}", sql_literal(db_type)));
        }
        for (key, value) in &self.options {
            options.push(format!("{key} {}", sql_literal(value)));
        }

        let alias = quote_ident(&self.alias);
        let mut sql = format!("ATTACH '{}' AS {alias}", quote_str(&self.location));
        if !options.is_empty() {
            let _ = write!(sql, " ({})", options.join(", "));
        }
        sql.push_str(";\n");
        if self.use_catalog {
            let _ = writeln!(sql, "USE {alias};");
        }
        Ok(sql)
    }

    /// Render `DETACH <alias>;`.
    ///
    /// `DuckDB` refuses to detach the current catalog, so callers that set
    /// [`Self::use_catalog`] must `USE` another catalog first.
    #[must_use]
    pub fn detach_sql(&self) -> String {
        format!("DETACH {};", quote_ident(&self.alias))
    }
}

/// Redacts option values, which may carry credentials such as `ENCRYPTION_KEY`.
impl fmt::Debug for AttachConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let option_keys: Vec<&str> = self.options.iter().map(|(key, _)| key.as_str()).collect();
        f.debug_struct("AttachConfig")
            .field("location", &self.location)
            .field("alias", &self.alias)
            .field("read_only", &self.read_only)
            .field("db_type", &self.db_type)
            .field("option_keys", &option_keys)
            .field("use_catalog", &self.use_catalog)
            .finish()
    }
}

impl From<RemoteAttachConfig> for AttachConfig {
    fn from(config: RemoteAttachConfig) -> Self {
        Self::new(config.location, config.alias)
            .read_only(config.read_only)
            .use_catalog(config.use_catalog)
    }
}

fn validate_word(value: &str, field: &str) -> Result<()> {
    let mut chars = value.chars();
    let valid = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
    if valid {
        Ok(())
    } else {
        Err(Error::invalid_config(format!(
            "{field} must be an identifier of ASCII letters, digits, and underscores"
        )))
    }
}

/// Configuration for attaching an existing local or remote (HTTP/S3) `DuckDB` database.
///
/// Prefer [`AttachConfig`], which also supports `READ_WRITE`, `TYPE`, and arbitrary
/// options; this type converts into it via [`From`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RemoteAttachConfig {
    /// Local path or `DuckDB`-supported remote URL (e.g. `https://...`, `s3://...`).
    pub location: String,
    /// `DuckDB` catalog alias used in `ATTACH ... AS <alias>`.
    pub alias: String,
    /// Attach in `READ_ONLY` mode (defaults to `true`).
    pub read_only: bool,
    /// Run `USE <alias>;` after attaching (defaults to `true`).
    pub use_catalog: bool,
}

impl RemoteAttachConfig {
    /// Create a read-only `ATTACH` configuration for `location` using the default alias.
    #[must_use]
    pub fn new(location: impl Into<String>) -> Self {
        Self {
            location: location.into(),
            alias: DEFAULT_REMOTE_ATTACH_ALIAS.to_owned(),
            read_only: true,
            use_catalog: true,
        }
    }

    /// Override the `DuckDB` catalog alias (defaults to `"source_database"`).
    #[must_use]
    pub fn with_alias(mut self, alias: impl Into<String>) -> Self {
        self.alias = alias.into();
        self
    }

    /// Toggle `READ_ONLY` mode on the `ATTACH` statement.
    #[must_use]
    pub const fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Toggle whether `USE <alias>;` is executed after `ATTACH`.
    #[must_use]
    pub const fn use_catalog(mut self, use_catalog: bool) -> Self {
        self.use_catalog = use_catalog;
        self
    }

    /// Render the `ATTACH` (and optional `USE`) SQL statements.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidConfig`] if `location` or `alias` is empty or contains NUL.
    pub fn attach_sql(&self) -> Result<String> {
        if self.location.trim().is_empty() || self.location.contains('\0') {
            return Err(Error::invalid_config(
                "remote attach location must be non-empty and contain no NUL",
            ));
        }
        if self.alias.trim().is_empty() || self.alias.contains('\0') {
            return Err(Error::invalid_config(
                "remote attach alias must be non-empty and contain no NUL",
            ));
        }
        let alias = quote_ident(&self.alias);
        let opts = if self.read_only { " (READ_ONLY)" } else { "" };
        let mut sql = format!("ATTACH '{}' AS {alias}{opts};\n", quote_str(&self.location));
        if self.use_catalog {
            let _ = writeln!(sql, "USE {alias};");
        }
        Ok(sql)
    }

    /// Render the SQL to switch away from and detach this catalog.
    #[must_use]
    pub fn detach_sql(&self) -> String {
        format!("USE memory; DETACH {};", quote_ident(&self.alias))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_default_attach() {
        let config = AttachConfig::new("/tmp/stage.duckdb", "stage");
        assert_eq!(
            config.attach_sql().unwrap(),
            "ATTACH '/tmp/stage.duckdb' AS \"stage\";\n"
        );
        assert_eq!(config.detach_sql(), "DETACH \"stage\";");
    }

    #[test]
    fn renders_access_mode_type_options_and_use() {
        let sql = AttachConfig::new("host=db dbname=o'hara", "pg")
            .read_only(false)
            .db_type("postgres")
            .option("schema", "public")
            .option("ENCRYPTION_KEY", "k'1")
            .use_catalog(true)
            .attach_sql()
            .unwrap();
        assert_eq!(
            sql,
            "ATTACH 'host=db dbname=o''hara' AS \"pg\" \
             (READ_WRITE, TYPE 'postgres', schema 'public', ENCRYPTION_KEY 'k''1');\n\
             USE \"pg\";\n"
        );

        let sql = AttachConfig::new("s3://bucket/db.duckdb", "a\"b")
            .read_only(true)
            .attach_sql()
            .unwrap();
        assert_eq!(
            sql,
            "ATTACH 's3://bucket/db.duckdb' AS \"a\"\"b\" (READ_ONLY);\n"
        );
    }

    #[test]
    fn rejects_invalid_configs() {
        assert!(AttachConfig::new(" ", "a").attach_sql().is_err());
        assert!(AttachConfig::new("x.db", "").attach_sql().is_err());
        assert!(AttachConfig::new("x\0.db", "a").attach_sql().is_err());
        assert!(
            AttachConfig::new("x.db", "a")
                .db_type("sql ite")
                .attach_sql()
                .is_err()
        );
        assert!(
            AttachConfig::new("x.db", "a")
                .option("1key", "v")
                .attach_sql()
                .is_err()
        );
        assert!(
            AttachConfig::new("x.db", "a")
                .option("k);", "v")
                .attach_sql()
                .is_err()
        );
        assert!(
            AttachConfig::new("x.db", "a")
                .option("read_only", "true")
                .attach_sql()
                .is_err()
        );
        assert!(
            AttachConfig::new("x.db", "a")
                .option("TYPE", "sqlite")
                .attach_sql()
                .is_err()
        );
        assert!(
            AttachConfig::new("x.db", "a")
                .option("k", "v\nw")
                .attach_sql()
                .is_err()
        );
    }

    #[test]
    fn debug_redacts_option_values() {
        let config = AttachConfig::new("x.db", "a").option("ENCRYPTION_KEY", "hunter2");
        let debug = format!("{config:?}");
        assert!(debug.contains("ENCRYPTION_KEY"));
        assert!(!debug.contains("hunter2"));
    }

    #[test]
    fn converts_remote_attach_config() {
        let remote = RemoteAttachConfig::new("https://host/db.duckdb").with_alias("src");
        let config = AttachConfig::from(remote.clone());
        assert_eq!(config.attach_sql().unwrap(), remote.attach_sql().unwrap());
    }
}
