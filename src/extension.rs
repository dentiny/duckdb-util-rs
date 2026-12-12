//! `DuckDB` extension installation and loading SQL builders.

use crate::{
    error::{Error, Result},
    sql::sql_literal,
};

/// Repository where a `DuckDB` extension is hosted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExtensionSource {
    /// Official `DuckDB` core extension repository.
    Core,
    /// `DuckDB` community extension repository (`FROM community`).
    Community,
    /// Custom extension repository URL or alias (`FROM '<repository>'`).
    Repository(String),
}

/// How a `DuckDB` extension is installed prior to `LOAD`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ExtensionInstallMode {
    /// Emit `FORCE INSTALL ...; LOAD ...;` (the default).
    #[default]
    ForceInstall,
    /// Emit `INSTALL ...; LOAD ...;`.
    Install,
    /// Emit `LOAD ...;` only, without attempting to install from a repository.
    /// Useful for offline environments or container images with pre-installed extensions.
    LoadOnly,
}

/// Specification for a `DuckDB` extension to install and/or load.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtensionSpec {
    /// Extension name (ASCII alphanumeric, `_`, or `-`).
    pub name: String,
    /// Repository hosting the extension (ignored when `install_mode` is [`ExtensionInstallMode::LoadOnly`]).
    pub source: ExtensionSource,
    /// Whether to `FORCE INSTALL`, `INSTALL`, or only `LOAD` the extension.
    pub install_mode: ExtensionInstallMode,
}

impl ExtensionSpec {
    /// Core `DuckDB` extension (with `FORCE INSTALL` enabled by default).
    #[must_use]
    pub fn core(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            source: ExtensionSource::Core,
            install_mode: ExtensionInstallMode::ForceInstall,
        }
    }

    /// Community `DuckDB` extension (with `FORCE INSTALL` enabled by default).
    #[must_use]
    pub fn community(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            source: ExtensionSource::Community,
            install_mode: ExtensionInstallMode::ForceInstall,
        }
    }

    /// Extension hosted in a custom repository URL or alias.
    #[must_use]
    pub fn from_repository(name: impl Into<String>, repository: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            source: ExtensionSource::Repository(repository.into()),
            install_mode: ExtensionInstallMode::ForceInstall,
        }
    }

    /// Pre-installed `DuckDB` extension loaded via `LOAD` only (no `INSTALL`).
    #[must_use]
    pub fn load_only(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            source: ExtensionSource::Core,
            install_mode: ExtensionInstallMode::LoadOnly,
        }
    }

    /// Set the [`ExtensionInstallMode`] (`ForceInstall`, `Install`, or `LoadOnly`).
    #[must_use]
    pub const fn install_mode(mut self, mode: ExtensionInstallMode) -> Self {
        self.install_mode = mode;
        self
    }

    /// Toggle whether `FORCE INSTALL` (`true`) or `INSTALL` (`false`) is used.
    #[must_use]
    pub const fn force_install(mut self, force: bool) -> Self {
        self.install_mode = if force {
            ExtensionInstallMode::ForceInstall
        } else {
            ExtensionInstallMode::Install
        };
        self
    }
}

/// Validate that a `DuckDB` extension name contains only ASCII alphanumerics, `_`, or `-`.
///
/// # Errors
///
/// Returns [`Error::InvalidConfig`] if `name` is empty or contains invalid characters.
pub fn validate_extension_name(name: &str) -> Result<()> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(Error::invalid_config(format!(
            "invalid duckdb extension name: {name:?}"
        )));
    }
    Ok(())
}

/// Render the `[FORCE ]INSTALL ...; LOAD ...;` (or `LOAD ...;`) SQL for an extension specification.
///
/// # Errors
///
/// Returns [`Error::InvalidConfig`] if `spec.name` contains invalid characters, or
/// if a custom repository string is empty or contains a NUL byte.
pub fn install_and_load_sql(spec: &ExtensionSpec) -> Result<String> {
    validate_extension_name(&spec.name)?;
    let install_verb = match spec.install_mode {
        ExtensionInstallMode::ForceInstall => "FORCE INSTALL",
        ExtensionInstallMode::Install => "INSTALL",
        ExtensionInstallMode::LoadOnly => return Ok(format!("LOAD {};", spec.name)),
    };
    let from_clause = match &spec.source {
        ExtensionSource::Core => String::new(),
        ExtensionSource::Community => " FROM community".to_owned(),
        ExtensionSource::Repository(repo) => {
            if repo.trim().is_empty() || repo.contains('\0') {
                return Err(Error::invalid_config(
                    "extension repository must be non-empty and contain no NUL",
                ));
            }
            format!(" FROM {}", sql_literal(repo))
        }
    };
    Ok(format!(
        "{install_verb} {name}{from_clause}; LOAD {name};",
        name = spec.name
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_core_community_repo_and_load_only_sql() {
        assert_eq!(
            install_and_load_sql(&ExtensionSpec::core("quack")).unwrap(),
            "FORCE INSTALL quack; LOAD quack;"
        );
        assert_eq!(
            install_and_load_sql(&ExtensionSpec::community("observefs").force_install(false))
                .unwrap(),
            "INSTALL observefs FROM community; LOAD observefs;"
        );
        assert_eq!(
            install_and_load_sql(&ExtensionSpec::from_repository(
                "my_ext",
                "https://ext.example.com"
            ))
            .unwrap(),
            "FORCE INSTALL my_ext FROM 'https://ext.example.com'; LOAD my_ext;"
        );
        assert_eq!(
            install_and_load_sql(&ExtensionSpec::load_only("duckdb_object_storage")).unwrap(),
            "LOAD duckdb_object_storage;"
        );
    }

    #[test]
    fn rejects_invalid_extension_name_or_repository() {
        assert!(install_and_load_sql(&ExtensionSpec::core("")).is_err());
        assert!(install_and_load_sql(&ExtensionSpec::core("bad;name")).is_err());
        assert!(install_and_load_sql(&ExtensionSpec::from_repository("ext", "  ")).is_err());
        assert!(install_and_load_sql(&ExtensionSpec::from_repository("ext", "a\0b")).is_err());
    }
}
