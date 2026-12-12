//! `cache_httpfs` caching policy SQL builders for remote object-storage and HTTP reads.

use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
};

use crate::{
    error::{Error, Result},
    sql::sql_literal,
};

/// `cache_httpfs` caching policy.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CachePolicy {
    /// Cache remote blocks in memory, bounded by `block_size * max_blocks` bytes.
    InMemory {
        /// Size of each cached block in bytes.
        block_size: u64,
        /// Maximum number of blocks held in memory.
        max_blocks: u64,
    },
    /// Cache remote blocks on disk, with an optional memory read-through cache.
    OnDisk {
        /// Caller-owned cache directory; `None` falls back to `default_directory` in [`Self::to_sql`].
        directory: Option<PathBuf>,
        /// Size of each cached block in bytes.
        block_size: u64,
        /// Number of memory blocks above the disk cache; zero disables this layer.
        max_in_memory_blocks: u64,
        /// Trigger disk eviction below this free-space threshold, in bytes.
        /// Zero retains `cache_httpfs`'s default 5% free-space reservation.
        min_free_disk_bytes: u64,
    },
}

impl Default for CachePolicy {
    /// A 128 MiB in-memory cache using 512 KiB blocks.
    fn default() -> Self {
        Self::InMemory {
            block_size: 524_288,
            max_blocks: 256,
        }
    }
}

impl CachePolicy {
    /// On-disk caching with 512 KiB blocks, a 128 MiB memory read-through cache,
    /// and the extension's default free-space reservation.
    #[must_use]
    pub const fn on_disk() -> Self {
        Self::OnDisk {
            directory: None,
            block_size: 524_288,
            max_in_memory_blocks: 256,
            min_free_disk_bytes: 0,
        }
    }

    /// Validate block sizes, capacities, and directory path before rendering SQL.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidConfig`] if block sizes or capacities overflow or
    /// are invalid, or if the cache directory is not a valid non-empty UTF-8 path.
    pub fn validate(&self) -> Result<()> {
        match *self {
            Self::InMemory {
                block_size,
                max_blocks,
            } => {
                if block_size == 0
                    || max_blocks == 0
                    || block_size.checked_mul(max_blocks).is_none()
                {
                    return Err(Error::invalid_config(
                        "cache block size and count must be positive with capacity fitting u64",
                    ));
                }
            }
            Self::OnDisk {
                block_size,
                max_in_memory_blocks,
                ref directory,
                ..
            } => {
                if let Some(directory) = directory {
                    let value = directory.to_str().ok_or_else(|| {
                        Error::invalid_config("cache directory must be a UTF-8 path")
                    })?;
                    if value.is_empty() || value.contains('\0') {
                        return Err(Error::invalid_config(
                            "cache directory must be non-empty without NUL",
                        ));
                    }
                }
                if block_size == 0 || block_size.checked_mul(max_in_memory_blocks).is_none() {
                    return Err(Error::invalid_config(
                        "disk cache block size must be positive and memory capacity must fit u64",
                    ));
                }
            }
        }
        Ok(())
    }

    /// Render the `SET GLOBAL cache_httpfs_* = ...;` SQL statements for this policy.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidConfig`] if validation fails.
    pub fn to_sql(&self, default_directory: &Path) -> Result<String> {
        self.validate()?;
        let settings = match self {
            Self::InMemory {
                block_size,
                max_blocks,
            } => vec![
                ("cache_httpfs_type", "'in_mem'".to_owned()),
                ("cache_httpfs_cache_block_size", block_size.to_string()),
                (
                    "cache_httpfs_max_in_mem_cache_block_count",
                    max_blocks.to_string(),
                ),
            ],
            Self::OnDisk {
                directory,
                block_size,
                max_in_memory_blocks,
                min_free_disk_bytes,
            } => {
                let mut settings = vec![
                    ("cache_httpfs_type", "'on_disk'".to_owned()),
                    ("cache_httpfs_cache_block_size", block_size.to_string()),
                    (
                        "cache_httpfs_disk_cache_reader_enable_memory_cache",
                        (*max_in_memory_blocks != 0).to_string(),
                    ),
                    (
                        "cache_httpfs_min_disk_bytes_for_cache",
                        min_free_disk_bytes.to_string(),
                    ),
                ];
                if *max_in_memory_blocks != 0 {
                    settings.push((
                        "cache_httpfs_disk_cache_reader_mem_cache_block_count",
                        max_in_memory_blocks.to_string(),
                    ));
                }
                let directory = directory.as_deref().unwrap_or(default_directory);
                settings.push(("cache_httpfs_cache_directories_config", "''".to_owned()));
                settings.push((
                    "cache_httpfs_cache_directory",
                    sql_literal(&directory.to_string_lossy()),
                ));
                settings
            }
        };
        let mut sql = String::new();
        for (name, value) in settings {
            let _ = writeln!(sql, "SET GLOBAL {name} = {value};");
        }
        Ok(sql)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_in_memory_and_on_disk_sql() {
        let mem = CachePolicy::default()
            .to_sql(Path::new("/tmp/default"))
            .unwrap();
        assert!(mem.contains("SET GLOBAL cache_httpfs_type = 'in_mem';"));

        let disk = CachePolicy::on_disk()
            .to_sql(Path::new("/tmp/cache"))
            .unwrap();
        assert!(disk.contains("SET GLOBAL cache_httpfs_type = 'on_disk';"));
        assert!(disk.contains("SET GLOBAL cache_httpfs_cache_directory = '/tmp/cache';"));
    }

    #[test]
    fn rejects_zero_or_overflowing_capacities() {
        assert!(
            CachePolicy::InMemory {
                block_size: 0,
                max_blocks: 1,
            }
            .validate()
            .is_err()
        );
        assert!(
            CachePolicy::InMemory {
                block_size: u64::MAX,
                max_blocks: 2,
            }
            .validate()
            .is_err()
        );
    }
}
