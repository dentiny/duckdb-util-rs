//! Object store secret SQL builders for `DuckDB`.

use std::fmt;

use crate::{
    error::{Error, Result},
    sql::{quote_ident, sql_literal},
};

/// Trait implemented by any `DuckDB` `CREATE [OR REPLACE] SECRET` configuration.
///
/// Library users can implement this trait on their own secret types (for example
/// GCS, Azure, Hugging Face, or `OpenDAL` secrets) to integrate with downstream
/// session wrappers alongside the built-in [`S3SecretConfig`].
pub trait DuckDbSecret {
    /// Render the `CREATE OR REPLACE SECRET ...` SQL statement.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidConfig`] if the secret configuration is invalid.
    fn to_sql(&self) -> Result<String>;
}

impl DuckDbSecret for S3SecretConfig {
    fn to_sql(&self) -> Result<String> {
        Self::to_sql(self)
    }
}

/// URL addressing style for S3-compatible object storage endpoints.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum S3UrlStyle {
    /// Path-style (`https://endpoint/bucket/key`), required by most S3-compatible stores.
    Path,
    /// Virtual-host style (`https://bucket.s3.region.amazonaws.com/key`).
    Vhost,
}

impl S3UrlStyle {
    const fn as_sql(self) -> &'static str {
        match self {
            Self::Path => "'path'",
            Self::Vhost => "'vhost'",
        }
    }
}

/// How `DuckDB` obtains credentials for an S3 secret.
#[derive(Clone, Eq, PartialEq)]
pub enum S3Credentials {
    /// Use `DuckDB`'s AWS `credential_chain` provider (e.g. `env`, instance metadata).
    CredentialChain {
        /// Optional explicit chain string such as `"env"`.
        chain: Option<String>,
    },
    /// Read static credentials from environment variables when rendering SQL.
    ///
    /// Embedded `DuckDB` has no `getenv`, so the values are resolved in Rust and
    /// written into the SQL as literals.
    EnvVars {
        /// Environment variable holding the access key ID.
        access_key_env: String,
        /// Environment variable holding the secret access key.
        secret_key_env: String,
    },
    /// Supply explicit static credentials.
    Static {
        /// Static access key ID.
        access_key_id: String,
        /// Static secret access key.
        secret_access_key: String,
        /// Optional temporary session token.
        session_token: Option<String>,
    },
    /// Anonymous (unsigned) access, carrying only region/endpoint/scope options.
    Anonymous,
}

impl fmt::Debug for S3Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CredentialChain { chain } => f
                .debug_struct("CredentialChain")
                .field("chain", chain)
                .finish(),
            Self::EnvVars {
                access_key_env,
                secret_key_env,
            } => f
                .debug_struct("EnvVars")
                .field("access_key_env", access_key_env)
                .field("secret_key_env", secret_key_env)
                .finish(),
            Self::Static {
                access_key_id,
                session_token,
                ..
            } => f
                .debug_struct("Static")
                .field("access_key_id", access_key_id)
                .field("secret_access_key", &"<REDACTED>")
                .field(
                    "session_token",
                    &session_token.as_ref().map(|_| "<REDACTED>"),
                )
                .finish(),
            Self::Anonymous => write!(f, "Anonymous"),
        }
    }
}

impl Default for S3Credentials {
    fn default() -> Self {
        Self::CredentialChain { chain: None }
    }
}

impl S3Credentials {
    /// Default AWS environment variables (`AWS_ACCESS_KEY_ID` / `AWS_SECRET_ACCESS_KEY`).
    #[must_use]
    pub fn aws_env() -> Self {
        Self::EnvVars {
            access_key_env: "AWS_ACCESS_KEY_ID".to_owned(),
            secret_key_env: "AWS_SECRET_ACCESS_KEY".to_owned(),
        }
    }

    /// Use `PROVIDER credential_chain` restricted to environment variables (`CHAIN 'env'`).
    #[must_use]
    pub fn credential_chain_env() -> Self {
        Self::CredentialChain {
            chain: Some("env".to_owned()),
        }
    }
}

/// Configuration for a `DuckDB` `CREATE OR REPLACE SECRET (... TYPE S3 ...)`.
///
/// The secret is always temporary (`DuckDB`'s default), so credentials are never
/// written to disk.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct S3SecretConfig {
    /// Secret name (must be a non-empty SQL identifier without NUL).
    pub name: String,
    /// Has no effect; the secret is always temporary. Will be removed in 0.2.
    pub temporary: bool,
    /// S3 region (e.g. `us-east-1`, `us-ashburn-1`).
    pub region: String,
    /// Optional S3-compatible endpoint URL or host.
    pub endpoint: Option<String>,
    /// Override URL style; defaults to [`S3UrlStyle::Path`] when `endpoint` is set.
    pub url_style: Option<S3UrlStyle>,
    /// Optional `SCOPE` prefix (e.g. `s3://my-bucket/prefix`).
    pub scope: Option<String>,
    /// Credential provider configuration.
    pub credentials: S3Credentials,
    /// When `true`, emits `VALIDATION 'none'`.
    pub disable_validation: bool,
}

impl S3SecretConfig {
    /// Create a temporary S3 secret using the default credential chain.
    #[must_use]
    pub fn new(name: impl Into<String>, region: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            temporary: true,
            region: region.into(),
            endpoint: None,
            url_style: None,
            scope: None,
            credentials: S3Credentials::default(),
            disable_validation: false,
        }
    }

    /// Has no effect; the secret is always temporary. Will be removed in 0.2.
    #[must_use]
    pub const fn temporary(mut self, temporary: bool) -> Self {
        self.temporary = temporary;
        self
    }

    /// Set the S3-compatible endpoint URL or hostname.
    #[must_use]
    pub fn with_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.endpoint = Some(endpoint.into());
        self
    }

    /// Set the secret `SCOPE` (e.g. `s3://bucket/prefix`).
    #[must_use]
    pub fn with_scope(mut self, scope: impl Into<String>) -> Self {
        self.scope = Some(scope.into());
        self
    }

    /// Set the credential provider.
    #[must_use]
    pub fn with_credentials(mut self, credentials: S3Credentials) -> Self {
        self.credentials = credentials;
        self
    }

    /// Override the URL addressing style.
    #[must_use]
    pub const fn with_url_style(mut self, style: S3UrlStyle) -> Self {
        self.url_style = Some(style);
        self
    }

    /// Toggle `VALIDATION 'none'`.
    #[must_use]
    pub const fn disable_validation(mut self, disable: bool) -> Self {
        self.disable_validation = disable;
        self
    }

    /// Render the `CREATE OR REPLACE SECRET ...` SQL statement.
    ///
    /// The SQL contains the credentials in plain text; never log it.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidConfig`] if `name` or `region` is blank or contains NUL,
    /// or if an [`S3Credentials::EnvVars`] variable is unset or empty.
    pub fn to_sql(&self) -> Result<String> {
        self.to_sql_with_env(|name| std::env::var(name).ok())
    }

    fn to_sql_with_env(&self, env: impl Fn(&str) -> Option<String>) -> Result<String> {
        if self.name.trim().is_empty() || self.name.contains('\0') {
            return Err(Error::invalid_config(
                "S3 secret name must be non-empty and contain no NUL",
            ));
        }
        if self.region.trim().is_empty() {
            return Err(Error::invalid_config("S3 secret region must be non-empty"));
        }

        let mut clauses = vec!["TYPE S3".to_owned()];
        match &self.credentials {
            S3Credentials::CredentialChain { chain } => {
                clauses.push("PROVIDER credential_chain".to_owned());
                if let Some(chain) = chain.as_deref().filter(|c| !c.is_empty()) {
                    clauses.push(format!("CHAIN {}", sql_literal(chain)));
                }
            }
            S3Credentials::EnvVars {
                access_key_env,
                secret_key_env,
            } => {
                let resolve = |var: &str| {
                    env(var).filter(|v| !v.is_empty()).ok_or_else(|| {
                        Error::invalid_config(format!("environment variable {var} is not set"))
                    })
                };
                clauses.push("PROVIDER CONFIG".to_owned());
                clauses.push(format!("KEY_ID {}", sql_literal(&resolve(access_key_env)?)));
                clauses.push(format!("SECRET {}", sql_literal(&resolve(secret_key_env)?)));
            }
            S3Credentials::Static {
                access_key_id,
                secret_access_key,
                session_token,
            } => {
                clauses.push("PROVIDER CONFIG".to_owned());
                clauses.push(format!("KEY_ID {}", sql_literal(access_key_id)));
                clauses.push(format!("SECRET {}", sql_literal(secret_access_key)));
                if let Some(token) = session_token.as_deref().filter(|t| !t.is_empty()) {
                    clauses.push(format!("SESSION_TOKEN {}", sql_literal(token)));
                }
            }
            S3Credentials::Anonymous => {}
        }

        if self.disable_validation {
            clauses.push("VALIDATION 'none'".to_owned());
        }

        clauses.push(format!("REGION {}", sql_literal(&self.region)));

        if let Some(ep) = self.endpoint.as_deref().filter(|s| !s.is_empty()) {
            let (use_ssl, host) = parse_endpoint(ep);
            clauses.push(format!("ENDPOINT {}", sql_literal(host)));
            clauses.push(format!("USE_SSL {use_ssl}"));
            let style = self.url_style.unwrap_or(S3UrlStyle::Path);
            clauses.push(format!("URL_STYLE {}", style.as_sql()));
        } else if let Some(style) = self.url_style {
            clauses.push(format!("URL_STYLE {}", style.as_sql()));
        }

        if let Some(scope) = self.scope.as_deref().filter(|s| !s.is_empty()) {
            clauses.push(format!("SCOPE {}", sql_literal(scope)));
        }

        let body = clauses
            .into_iter()
            .map(|c| format!("    {c}"))
            .collect::<Vec<_>>()
            .join(",\n");
        Ok(format!(
            "CREATE OR REPLACE SECRET {} (\n{body}\n);\n",
            quote_ident(&self.name)
        ))
    }
}

/// Split an endpoint URL into `(use_ssl, host_without_scheme_or_trailing_slash)`.
#[must_use]
pub fn parse_endpoint(endpoint: &str) -> (bool, &str) {
    let (use_ssl, host) = if let Some(h) = endpoint.strip_prefix("http://") {
        (false, h)
    } else if let Some(h) = endpoint.strip_prefix("https://") {
        (true, h)
    } else {
        (true, endpoint)
    };
    (use_ssl, host.trim_end_matches('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_static_credentials_in_debug_output() {
        let secret =
            S3SecretConfig::new("prod_s3", "us-east-1").with_credentials(S3Credentials::Static {
                access_key_id: "AKIAEXAMPLE".to_owned(),
                secret_access_key: "top-secret-value".to_owned(),
                session_token: Some("top-secret-token".to_owned()),
            });
        let debug = format!("{secret:?}");
        assert!(debug.contains("AKIAEXAMPLE"));
        assert!(!debug.contains("top-secret-value"));
        assert!(!debug.contains("top-secret-token"));
        assert!(debug.contains("<REDACTED>"));
    }

    #[test]
    fn renders_minio_static_secret_sql() {
        let sql = S3SecretConfig::new("minio", "us-east-1")
            .temporary(false)
            .with_endpoint("http://127.0.0.1:9000/")
            .with_scope("s3://bucket/prefix")
            .with_credentials(S3Credentials::Static {
                access_key_id: "admin".to_owned(),
                secret_access_key: "secret".to_owned(),
                session_token: None,
            })
            .to_sql()
            .unwrap();

        assert!(sql.starts_with("CREATE OR REPLACE SECRET \"minio\" (\n"));
        assert!(sql.contains("ENDPOINT '127.0.0.1:9000'"));
        assert!(sql.contains("USE_SSL false"));
        assert!(sql.contains("URL_STYLE 'path'"));
        assert!(sql.contains("SCOPE 's3://bucket/prefix'"));
    }

    #[test]
    fn renders_anonymous_and_credential_chain_sql() {
        let anon = S3SecretConfig::new("pub", "us-west-2")
            .with_credentials(S3Credentials::Anonymous)
            .to_sql()
            .unwrap();
        assert!(!anon.contains("PROVIDER"));
        assert!(anon.contains("REGION 'us-west-2'"));

        let chain = S3SecretConfig::new("irsa", "us-east-1")
            .with_credentials(S3Credentials::credential_chain_env())
            .to_sql()
            .unwrap();
        assert!(chain.contains("PROVIDER credential_chain"));
        assert!(chain.contains("CHAIN 'env'"));
    }

    #[test]
    fn never_renders_temp_keyword() {
        for temporary in [true, false] {
            let sql = S3SecretConfig::new("s", "us-east-1")
                .temporary(temporary)
                .to_sql()
                .unwrap();
            assert!(sql.starts_with("CREATE OR REPLACE SECRET \"s\" (\n"));
        }
    }

    #[test]
    fn resolves_env_var_credentials_into_literals() {
        let secret =
            S3SecretConfig::new("env", "us-east-1").with_credentials(S3Credentials::aws_env());
        let sql = secret
            .to_sql_with_env(|name| match name {
                "AWS_ACCESS_KEY_ID" => Some("key'id".to_owned()),
                "AWS_SECRET_ACCESS_KEY" => Some("secret".to_owned()),
                _ => None,
            })
            .unwrap();
        assert!(!sql.contains("getenv"));
        assert!(sql.contains("KEY_ID 'key''id'"));
        assert!(sql.contains("SECRET 'secret'"));

        let err = secret
            .to_sql_with_env(|name| (name == "AWS_ACCESS_KEY_ID").then(|| "id".to_owned()))
            .unwrap_err();
        assert!(err.to_string().contains("AWS_SECRET_ACCESS_KEY"));
        assert!(secret.to_sql_with_env(|_| Some(String::new())).is_err());
    }

    #[test]
    fn rejects_blank_name_or_region() {
        assert!(S3SecretConfig::new("", "us-east-1").to_sql().is_err());
        assert!(S3SecretConfig::new("ok", "  ").to_sql().is_err());
    }
}
