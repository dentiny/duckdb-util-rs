# duckdb-util-rs

Zero-dependency, connection-agnostic Rust utilities for building validated DuckDB SQL statements and configuration.

Because `duckdb-util` does **not** depend on `duckdb` (`duckdb-rs`) or `libduckdb-sys`, it compiles instantaneously with zero C/C++ build overhead and works identically across `duckdb-rs` bindings, installed `duckdb` CLI wrappers, and DuckDB extension hosts.

## Installation

Add `duckdb-util` to your `Cargo.toml`:

```toml
[dependencies]
duckdb-util = { git = "https://github.com/dentiny/duckdb-util-rs" }
```

## Modules

| Module | Types & Helpers | Purpose |
| --- | --- | --- |
| `sql` | `quote_str`, `sql_literal`, `quote_path`, `quote_ident`, `validate_non_empty`, `validate_no_control_chars` | Safe DuckDB SQL string, path, and identifier quoting |
| `extension` | `ExtensionSpec`, `ExtensionSource`, `ExtensionInstallMode`, `install_and_load_sql` | Core, community, custom-repo, and load-only extension SQL |
| `secret` | `DuckDbSecret`, `S3SecretConfig`, `S3Credentials`, `S3UrlStyle`, `parse_endpoint` | Typed S3/MinIO secrets (with redacted `Debug`) and extensible `DuckDbSecret` trait |
| `object_fs` | `ObjectStorageMount`, `ObjectFsBackend`, `ObjfsCacheConfig` | Ordered `duckdb_object_storage` (`duckdb_objfs://`) setup, checkpoint, and detach SQL |
| `cache_httpfs` | `CachePolicy` | In-memory and on-disk `cache_httpfs` configuration SQL |
| `attach` | `AttachConfig`, `RemoteAttachConfig` | `ATTACH` (access mode, `TYPE`, arbitrary options) and `DETACH` SQL |
| `quack` | `QuackServeConfig`, `QuackServeInfo`, `QuackAttachConfig` | `quack` remote protocol server/client SQL (with redacted tokens) |
| `error` | `Error`, `Result` | Lightweight configuration validation error type |

## Examples

### Extensions

```rust
use duckdb_util::{ExtensionSpec, install_and_load_sql};

let load_objfs = install_and_load_sql(&ExtensionSpec::load_only("duckdb_object_storage"))?;
let install_quack = install_and_load_sql(&ExtensionSpec::core("quack"))?;
```

### S3 Secrets & Custom `DuckDbSecret`

```rust
use duckdb_util::{DuckDbSecret, S3Credentials, S3SecretConfig};

let secret = S3SecretConfig::new("objfs_s3", "us-east-1")
    .with_endpoint("http://minio:9000")
    .with_scope("s3://analytics/duckdb")
    .with_credentials(S3Credentials::Static {
        access_key_id: "minioadmin".to_owned(),
        secret_access_key: "miniosecret".to_owned(),
        session_token: None,
    });

let sql = secret.to_sql()?;
```

Implement `DuckDbSecret` for your own secret types (GCS, Azure, Hugging Face, OpenDAL, etc.) to share the same abstraction.

### `duckdb_object_storage` Mount

```rust
use duckdb_util::{ObjectFsBackend, ObjectStorageMount, ObjfsCacheConfig};

let mount = ObjectStorageMount::new(
    "main.db",
    ObjectFsBackend::S3 {
        bucket: "analytics".to_owned(),
        root: "duckdb".to_owned(),
    },
)
.with_attach_alias("objdb")
.with_cache(ObjfsCacheConfig {
    memory_cache_size: Some(268_435_456),
    metadata_cache_size: Some(67_108_864),
    ..Default::default()
});

// Emits all `SET duckdb_objfs_*` before `ATTACH 'duckdb_objfs://main.db'`
let setup_sql = mount.setup_sql(false)?;
let checkpoint_sql = mount.checkpoint_sql();
```

### `ATTACH`

```rust
use duckdb_util::AttachConfig;

// ATTACH '/tmp/stage.duckdb' AS "stage" (READ_ONLY);
let stage = AttachConfig::new("/tmp/stage.duckdb", "stage").read_only(true);
let attach_sql = stage.attach_sql()?;
let detach_sql = stage.detach_sql();

// ATTACH 'app.db' AS "app" (TYPE 'sqlite');
let app = AttachConfig::new("app.db", "app").db_type("sqlite");

// ATTACH 'new.duckdb' AS "new" (READ_WRITE, STORAGE_VERSION 'v1.2.0');
let new = AttachConfig::new("new.duckdb", "new")
    .read_only(false)
    .option("STORAGE_VERSION", "v1.2.0");
```

### `quack` Remote Protocol

```rust
use duckdb_util::{QuackAttachConfig, QuackServeConfig};

let serve = QuackServeConfig::new("quack:0.0.0.0:9494", "super-secret-token")
    .allow_other_hostname(true)
    .disable_ssl(true);
let serve_sql = serve.serve_sql()?;

let attach = QuackAttachConfig::new("quack:duckdb-objserver:9494", "super-secret-token")
    .with_alias("remote")
    .disable_ssl(true);
let attach_sql = attach.attach_sql()?;
```

## License

MIT
