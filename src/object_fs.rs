//! `duckdb_object_storage` (`duckdb_objfs://`, `SlateDB`-backed) mount SQL builders.

use std::{
    fmt::{self, Write as _},
    path::PathBuf,
};

use crate::{
    error::{Error, Result},
    sql::{quote_ident, quote_path, quote_str, validate_no_control_chars},
};

/// Default catalog alias used when attaching a `duckdb_objfs://` database.
pub const DEFAULT_ATTACH_ALIAS: &str = "obj";

/// Storage backend for a `duckdb_object_storage` (`SlateDB`) database.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ObjectFsBackend {
    /// S3 or S3-compatible object storage backend.
    S3 {
        /// Object storage bucket name.
        bucket: String,
        /// Key prefix inside the bucket (empty string for bucket root).
        root: String,
    },
    /// Local filesystem directory backend (useful for local development and tests).
    Local {
        /// Root directory on the local filesystem.
        root: PathBuf,
    },
    /// Ephemeral in-memory backend (useful for tests).
    Memory,
}

/// Optional `SlateDB` Foyer memory & local persistent SST cache settings for `duckdb_object_storage`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ObjfsCacheConfig {
    /// Foyer data-block cache capacity in bytes (`duckdb_objfs_memory_cache_size`).
    pub memory_cache_size: Option<u64>,
    /// Foyer SST metadata cache capacity in bytes (`duckdb_objfs_metadata_cache_size`).
    pub metadata_cache_size: Option<u64>,
    /// In-memory cache shard count (`0` selects CPU count).
    pub cache_shards: Option<u64>,
    /// Local directory for persistent SST cache; `None` leaves it disabled.
    pub persistent_cache_path: Option<PathBuf>,
    /// Persistent SST cache capacity in bytes.
    pub persistent_cache_size: Option<u64>,
    /// Persistent SST cache part size in bytes.
    pub persistent_cache_part_size: Option<u64>,
    /// Populate persistent cache from memtable flush output.
    pub persistent_cache_on_flush: Option<bool>,
    /// Populate persistent cache from compaction output.
    pub persistent_cache_on_compaction: Option<bool>,
}

/// Mount specification for a `duckdb_object_storage` (`duckdb_objfs://`) database.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObjectStorageMount {
    /// Logical `DuckDB` filename inside `duckdb_objfs://` (e.g. `main.db`).
    pub db_name: String,
    /// `DuckDB` catalog alias used in `ATTACH ... AS <alias>; USE <alias>;`.
    pub attach_alias: String,
    /// Underlying object store backend.
    pub backend: ObjectFsBackend,
    /// Optional Foyer memory / persistent SST cache tuning.
    pub cache: ObjfsCacheConfig,
}

impl ObjectStorageMount {
    /// Create a mount using the default catalog alias (`"obj"`).
    #[must_use]
    pub fn new(db_name: impl Into<String>, backend: ObjectFsBackend) -> Self {
        Self {
            db_name: db_name.into(),
            attach_alias: DEFAULT_ATTACH_ALIAS.to_owned(),
            backend,
            cache: ObjfsCacheConfig::default(),
        }
    }

    /// Override the `DuckDB` catalog alias used when attaching (defaults to `"obj"`).
    #[must_use]
    pub fn with_attach_alias(mut self, alias: impl Into<String>) -> Self {
        self.attach_alias = alias.into();
        self
    }

    /// Configure Foyer memory and persistent SST cache settings.
    #[must_use]
    pub fn with_cache(mut self, cache: ObjfsCacheConfig) -> Self {
        self.cache = cache;
        self
    }

    /// Return the matching `s3://...` secret `SCOPE` for an [`ObjectFsBackend::S3`] mount.
    ///
    /// Returns `None` for non-S3 backends or if the S3 bucket name is blank.
    #[must_use]
    pub fn s3_scope(&self) -> Option<String> {
        match &self.backend {
            ObjectFsBackend::S3 { bucket, root } => {
                if bucket.trim().is_empty() {
                    return None;
                }
                let trimmed = root.trim_matches('/');
                if trimmed.is_empty() {
                    Some(format!("s3://{bucket}"))
                } else {
                    Some(format!("s3://{bucket}/{trimmed}"))
                }
            }
            ObjectFsBackend::Local { .. } | ObjectFsBackend::Memory => None,
        }
    }

    /// Render the ordered `SET duckdb_objfs_*`, `ATTACH`, and `USE` SQL statements.
    ///
    /// All `SET duckdb_objfs_*` statements are emitted before `ATTACH`, as required
    /// by `duckdb_object_storage`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidConfig`] if `db_name`, `attach_alias`, `bucket`, or
    /// any configured path is invalid.
    pub fn setup_sql(&self, read_only: bool) -> Result<String> {
        let db_name = self.db_name.trim_start_matches('/');
        if db_name.is_empty() {
            return Err(Error::invalid_config(
                "object storage db_name must be non-empty",
            ));
        }
        validate_no_control_chars(db_name, "object storage db_name")?;
        if db_name.starts_with("duckdb_objfs://") {
            return Err(Error::invalid_config(
                "object storage db_name must not include the 'duckdb_objfs://' scheme prefix",
            ));
        }
        if self.attach_alias.trim().is_empty() || self.attach_alias.contains('\0') {
            return Err(Error::invalid_config(
                "object storage attach_alias must be non-empty and contain no NUL",
            ));
        }

        let mut sql = String::new();
        match &self.backend {
            ObjectFsBackend::Local { root } => {
                let _ = writeln!(sql, "SET duckdb_objfs_backend = 'local';");
                let _ = writeln!(sql, "SET duckdb_objfs_root = '{}';", quote_path(root));
            }
            ObjectFsBackend::Memory => {
                let _ = writeln!(sql, "SET duckdb_objfs_backend = 'memory';");
            }
            ObjectFsBackend::S3 { bucket, root } => {
                if bucket.trim().is_empty() {
                    return Err(Error::invalid_config(
                        "object storage S3 bucket must be non-empty",
                    ));
                }
                validate_no_control_chars(bucket, "duckdb_objfs_bucket")?;
                validate_no_control_chars(root, "duckdb_objfs_root")?;
                let trimmed_root = root.trim_matches('/');
                let _ = writeln!(sql, "SET duckdb_objfs_backend = 's3';");
                let _ = writeln!(sql, "SET duckdb_objfs_bucket = '{}';", quote_str(bucket));
                if !trimmed_root.is_empty() {
                    let _ = writeln!(
                        sql,
                        "SET duckdb_objfs_root = '{}';",
                        quote_str(trimmed_root)
                    );
                }
            }
        }

        write_cache_settings(&mut sql, &self.cache)?;

        let alias = quote_ident(&self.attach_alias);
        let opts = if read_only { " (READ_ONLY)" } else { "" };
        let _ = writeln!(
            sql,
            "ATTACH 'duckdb_objfs://{}' AS {alias}{opts};",
            quote_str(db_name)
        );
        let _ = writeln!(sql, "USE {alias};");
        Ok(sql)
    }

    /// Render `CHECKPOINT <alias>;`.
    #[must_use]
    pub fn checkpoint_sql(&self) -> String {
        format!("CHECKPOINT {};", quote_ident(&self.attach_alias))
    }

    /// Render the SQL to cleanly switch away from and detach this database.
    #[must_use]
    pub fn detach_sql(&self) -> String {
        format!("USE memory; DETACH {};", quote_ident(&self.attach_alias))
    }
}

fn write_cache_settings(sql: &mut String, cache: &ObjfsCacheConfig) -> Result<()> {
    if let Some(v) = cache.memory_cache_size {
        let _ = writeln!(sql, "SET duckdb_objfs_memory_cache_size = {v};");
    }
    if let Some(v) = cache.metadata_cache_size {
        let _ = writeln!(sql, "SET duckdb_objfs_metadata_cache_size = {v};");
    }
    if let Some(v) = cache.cache_shards {
        let _ = writeln!(sql, "SET duckdb_objfs_cache_shards = {v};");
    }
    if let Some(path) = &cache.persistent_cache_path {
        let value = path.to_str().ok_or_else(|| {
            Error::invalid_config("duckdb_objfs_persistent_cache_path must be valid UTF-8")
        })?;
        validate_no_control_chars(value, "duckdb_objfs_persistent_cache_path")?;
        let _ = writeln!(
            sql,
            "SET duckdb_objfs_persistent_cache_path = '{}';",
            quote_path(path)
        );
    }
    if let Some(v) = cache.persistent_cache_size {
        let _ = writeln!(sql, "SET duckdb_objfs_persistent_cache_size = {v};");
    }
    if let Some(v) = cache.persistent_cache_part_size {
        let _ = writeln!(sql, "SET duckdb_objfs_persistent_cache_part_size = {v};");
    }
    if let Some(v) = cache.persistent_cache_on_flush {
        let _ = writeln!(sql, "SET duckdb_objfs_persistent_cache_on_flush = {v};");
    }
    if let Some(v) = cache.persistent_cache_on_compaction {
        let _ = writeln!(
            sql,
            "SET duckdb_objfs_persistent_cache_on_compaction = {v};"
        );
    }
    Ok(())
}

impl fmt::Display for ObjectStorageMount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.backend {
            ObjectFsBackend::Local { root } => {
                write!(
                    f,
                    "duckdb_objfs://{} (local:{})",
                    self.db_name,
                    root.display()
                )
            }
            ObjectFsBackend::Memory => write!(f, "duckdb_objfs://{} (memory)", self.db_name),
            ObjectFsBackend::S3 { bucket, root } => {
                let trimmed = root.trim_matches('/');
                if trimmed.is_empty() {
                    write!(f, "duckdb_objfs://{} (s3://{bucket})", self.db_name)
                } else {
                    write!(
                        f,
                        "duckdb_objfs://{} (s3://{bucket}/{trimmed})",
                        self.db_name
                    )
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_ordered_s3_mount_with_cache_settings() {
        let mount = ObjectStorageMount::new(
            "main.db",
            ObjectFsBackend::S3 {
                bucket: "prod-bucket".to_owned(),
                root: "/duckdb-data/".to_owned(),
            },
        )
        .with_attach_alias("objdb")
        .with_cache(ObjfsCacheConfig {
            memory_cache_size: Some(268_435_456),
            metadata_cache_size: Some(67_108_864),
            persistent_cache_path: Some(PathBuf::from("/var/cache/objfs")),
            ..Default::default()
        });

        assert_eq!(
            mount.s3_scope().as_deref(),
            Some("s3://prod-bucket/duckdb-data")
        );

        let sql = mount.setup_sql(false).unwrap();
        let set_pos = sql.find("SET duckdb_objfs_memory_cache_size").unwrap();
        let attach_pos = sql.find("ATTACH 'duckdb_objfs://main.db'").unwrap();
        assert!(set_pos < attach_pos);
        assert!(sql.contains("SET duckdb_objfs_bucket = 'prod-bucket';"));
        assert!(sql.contains("SET duckdb_objfs_root = 'duckdb-data';"));
        assert!(sql.contains("SET duckdb_objfs_persistent_cache_path = '/var/cache/objfs';"));
        assert!(sql.contains("USE \"objdb\";"));
    }

    #[test]
    fn rejects_invalid_db_name_or_bucket() {
        assert!(
            ObjectStorageMount::new("duckdb_objfs://main.db", ObjectFsBackend::Memory)
                .setup_sql(false)
                .is_err()
        );
        assert!(
            ObjectStorageMount::new(
                "main.db",
                ObjectFsBackend::S3 {
                    bucket: "  ".to_owned(),
                    root: String::new(),
                },
            )
            .setup_sql(false)
            .is_err()
        );
    }
}
