//! `DuckDB` `quack` remote protocol server and client SQL builders.

use std::{fmt, fmt::Write as _, path::PathBuf};

use crate::{
    error::{Error, Result},
    sql::{quote_ident, sql_literal, validate_no_control_chars, validate_non_empty},
};

/// Server-side configuration for `CALL quack_serve(...)`.
#[derive(Clone, Eq, PartialEq)]
pub struct QuackServeConfig {
    /// Listen URI using the `quack:` scheme, e.g. `"quack:0.0.0.0:9494"`.
    pub listen_uri: String,
    /// Allow binding to a non-local hostname (e.g. `0.0.0.0`).
    pub allow_other_hostname: bool,
    /// Authentication token (minimum 4 characters, redacted in [`fmt::Debug`]).
    pub token: String,
    /// Serve plain HTTP instead of HTTPS.
    pub disable_ssl: bool,
    /// Optional TLS certificate file path.
    pub ssl_cert_file: Option<PathBuf>,
    /// Optional TLS private key file path.
    pub ssl_key_file: Option<PathBuf>,
}

impl fmt::Debug for QuackServeConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QuackServeConfig")
            .field("listen_uri", &self.listen_uri)
            .field("allow_other_hostname", &self.allow_other_hostname)
            .field("token", &"<REDACTED>")
            .field("disable_ssl", &self.disable_ssl)
            .field("ssl_cert_file", &self.ssl_cert_file)
            .field("ssl_key_file", &self.ssl_key_file)
            .finish()
    }
}

impl QuackServeConfig {
    /// Create a `quack_serve` configuration with SSL disabled (suitable for local or cluster-internal `ClusterIP`).
    #[must_use]
    pub fn new(listen_uri: impl Into<String>, token: impl Into<String>) -> Self {
        Self {
            listen_uri: listen_uri.into(),
            allow_other_hostname: false,
            token: token.into(),
            disable_ssl: true,
            ssl_cert_file: None,
            ssl_key_file: None,
        }
    }

    /// Toggle `allow_other_hostname`.
    #[must_use]
    pub const fn allow_other_hostname(mut self, allow: bool) -> Self {
        self.allow_other_hostname = allow;
        self
    }

    /// Toggle `disable_ssl`.
    #[must_use]
    pub const fn disable_ssl(mut self, disable_ssl: bool) -> Self {
        self.disable_ssl = disable_ssl;
        self
    }

    /// Configure explicit TLS certificate and key files (sets `disable_ssl = false`).
    #[must_use]
    pub fn with_ssl_files(mut self, cert: PathBuf, key: PathBuf) -> Self {
        self.ssl_cert_file = Some(cert);
        self.ssl_key_file = Some(key);
        self.disable_ssl = false;
        self
    }

    /// Validate URI, token length, and TLS file pairing.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidConfig`] if any field is invalid.
    pub fn validate(&self) -> Result<()> {
        validate_quack_uri(&self.listen_uri, "listen_uri")?;
        validate_token(&self.token)?;
        if self.ssl_cert_file.is_some() != self.ssl_key_file.is_some() {
            return Err(Error::invalid_config(
                "ssl_cert_file and ssl_key_file must both be set or both omitted",
            ));
        }
        Ok(())
    }

    /// Render `CALL quack_serve(...);`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidConfig`] if configuration validation fails.
    pub fn serve_sql(&self) -> Result<String> {
        self.validate()?;
        let mut args = vec![
            sql_literal(&self.listen_uri),
            format!("allow_other_hostname = {}", self.allow_other_hostname),
            format!("token = {}", sql_literal(&self.token)),
            format!("disable_ssl = {}", self.disable_ssl),
        ];

        if let (Some(cert), Some(key)) = (&self.ssl_cert_file, &self.ssl_key_file) {
            let cert_str = cert
                .to_str()
                .ok_or_else(|| Error::invalid_config("ssl_cert_file must be valid UTF-8"))?;
            let key_str = key
                .to_str()
                .ok_or_else(|| Error::invalid_config("ssl_key_file must be valid UTF-8"))?;
            validate_no_control_chars(cert_str, "ssl_cert_file")?;
            validate_no_control_chars(key_str, "ssl_key_file")?;
            args.push(format!("ssl_cert_file = {}", sql_literal(cert_str)));
            args.push(format!("ssl_key_file = {}", sql_literal(key_str)));
        }

        Ok(format!("CALL quack_serve({});", args.join(", ")))
    }

    /// Render `CALL quack_stop(...);`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidConfig`] if `listen_uri` is invalid.
    pub fn stop_sql(&self) -> Result<String> {
        validate_quack_uri(&self.listen_uri, "listen_uri")?;
        Ok(format!(
            "CALL quack_stop({});",
            sql_literal(&self.listen_uri)
        ))
    }
}

/// Metadata returned by `CALL quack_serve(...)`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QuackServeInfo {
    /// Active `quack:` listen URI.
    pub listen_uri: String,
    /// Underlying HTTP(S) URL reported by the server, if present.
    pub http_url: Option<String>,
}

/// Client-side configuration for attaching to a remote `quack` server.
#[derive(Clone, Eq, PartialEq)]
pub struct QuackAttachConfig {
    /// Remote server URI, e.g. `"quack:duckdb-objserver:9494"`.
    pub endpoint_uri: String,
    /// Local catalog alias (default `"remote"`).
    pub alias: String,
    /// Authentication token (redacted in [`fmt::Debug`]).
    pub token: String,
    /// Disable SSL for cluster-internal `ClusterIP` connections (default `true`).
    pub disable_ssl: bool,
    /// Whether to execute `CONNECT <alias>;` after `ATTACH` to route the full session.
    pub connect: bool,
    /// Optional heartbeat timeout in seconds.
    pub heartbeat_timeout: Option<u64>,
}

impl fmt::Debug for QuackAttachConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QuackAttachConfig")
            .field("endpoint_uri", &self.endpoint_uri)
            .field("alias", &self.alias)
            .field("token", &"<REDACTED>")
            .field("disable_ssl", &self.disable_ssl)
            .field("connect", &self.connect)
            .field("heartbeat_timeout", &self.heartbeat_timeout)
            .finish()
    }
}

impl QuackAttachConfig {
    /// Create a `quack` client attach configuration (defaults: alias `"remote"`, `disable_ssl = true`, `connect = true`).
    #[must_use]
    pub fn new(endpoint_uri: impl Into<String>, token: impl Into<String>) -> Self {
        Self {
            endpoint_uri: endpoint_uri.into(),
            alias: "remote".to_owned(),
            token: token.into(),
            disable_ssl: true,
            connect: true,
            heartbeat_timeout: None,
        }
    }

    /// Override the local catalog alias.
    #[must_use]
    pub fn with_alias(mut self, alias: impl Into<String>) -> Self {
        self.alias = alias.into();
        self
    }

    /// Toggle `DISABLE_SSL`.
    #[must_use]
    pub const fn disable_ssl(mut self, disable_ssl: bool) -> Self {
        self.disable_ssl = disable_ssl;
        self
    }

    /// Toggle whether `CONNECT <alias>;` is emitted after `ATTACH`.
    #[must_use]
    pub const fn connect(mut self, connect: bool) -> Self {
        self.connect = connect;
        self
    }

    /// Set `HEARTBEAT_TIMEOUT` in seconds.
    #[must_use]
    pub const fn heartbeat_timeout(mut self, seconds: u64) -> Self {
        self.heartbeat_timeout = Some(seconds);
        self
    }

    /// Validate endpoint URI, alias, and token.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidConfig`] if any field is invalid.
    pub fn validate(&self) -> Result<()> {
        validate_quack_uri(&self.endpoint_uri, "endpoint_uri")?;
        validate_non_empty(&self.alias, "quack attach alias")?;
        validate_token(&self.token)?;
        Ok(())
    }

    /// Render `ATTACH 'quack:...' AS <alias> (...);` (and optional `CONNECT <alias>;`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidConfig`] if validation fails.
    pub fn attach_sql(&self) -> Result<String> {
        self.validate()?;
        let alias = quote_ident(&self.alias);
        let mut opts = vec![
            format!("TOKEN {}", sql_literal(&self.token)),
            format!("DISABLE_SSL {}", self.disable_ssl),
        ];
        if let Some(timeout) = self.heartbeat_timeout {
            opts.push(format!("HEARTBEAT_TIMEOUT {timeout}"));
        }

        let mut sql = format!(
            "ATTACH {} AS {alias} ({});\n",
            sql_literal(&self.endpoint_uri),
            opts.join(", ")
        );
        if self.connect {
            let _ = writeln!(sql, "CONNECT {alias};");
        }
        Ok(sql)
    }

    /// Render `DETACH <alias>;`.
    #[must_use]
    pub fn detach_sql(&self) -> String {
        format!("DETACH {};", quote_ident(&self.alias))
    }
}

fn validate_quack_uri(uri: &str, field: &str) -> Result<()> {
    if !uri.starts_with("quack:") || uri.len() <= "quack:".len() {
        return Err(Error::invalid_config(format!(
            "{field} must start with 'quack:' and include a host (got {uri:?})"
        )));
    }
    validate_no_control_chars(uri, field)
}

fn validate_token(token: &str) -> Result<()> {
    if token.len() < 4 {
        return Err(Error::invalid_config(
            "quack authentication token must be at least 4 characters",
        ));
    }
    validate_no_control_chars(token, "quack token")
}
