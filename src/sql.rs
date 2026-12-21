//! SQL quoting and validation helpers for `DuckDB` DDL and configuration statements.

use std::path::Path;

use crate::error::{Error, Result};

/// Escape single quotes inside a SQL string literal (without surrounding quotes).
#[must_use]
pub fn quote_str(value: &str) -> String {
    value.replace('\'', "''")
}

/// Format a value as a single-quoted SQL string literal.
#[must_use]
pub fn sql_literal(value: &str) -> String {
    format!("'{}'", quote_str(value))
}

/// Escape a filesystem path for embedding inside a single-quoted SQL string literal.
#[must_use]
pub fn quote_path(path: &Path) -> String {
    quote_str(&path.to_string_lossy())
}

/// Format an identifier as a double-quoted `DuckDB` SQL identifier.
#[must_use]
pub fn quote_ident(ident: &str) -> String {
    format!("\"{}\"", ident.replace('"', "\"\""))
}

/// Validate and join identifier parts into a dot-separated, double-quoted `DuckDB` SQL identifier
/// (e.g. `qualified_ident(&["objdb", "main", "items"])` -> `"\"objdb\".\"main\".\"items\""`).
///
/// # Errors
///
/// Returns [`Error::InvalidConfig`] if `parts` is empty or any part is blank or contains control
/// characters.
pub fn qualified_ident<S: AsRef<str>>(parts: &[S]) -> Result<String> {
    if parts.is_empty() {
        return Err(Error::invalid_config(
            "qualified identifier must have at least one part",
        ));
    }
    let mut out = String::new();
    for (idx, part) in parts.iter().enumerate() {
        let part = part.as_ref();
        validate_non_empty(part, "identifier part")?;
        if idx > 0 {
            out.push('.');
        }
        out.push_str(&quote_ident(part));
    }
    Ok(out)
}

/// Validate that a configuration string is non-empty and free of control characters.
///
/// # Errors
///
/// Returns [`Error::InvalidConfig`] if `value` is blank or contains control characters.
pub fn validate_non_empty(value: &str, field: &str) -> Result<()> {
    if value.trim().is_empty() {
        return Err(Error::invalid_config(format!("{field} must be non-empty")));
    }
    validate_no_control_chars(value, field)
}

/// Validate that a configuration string does not contain control characters (including NUL/newlines).
///
/// # Errors
///
/// Returns [`Error::InvalidConfig`] if `value` contains any control character.
pub fn validate_no_control_chars(value: &str, field: &str) -> Result<()> {
    if value.chars().any(char::is_control) {
        return Err(Error::invalid_config(format!(
            "{field} must not contain control characters"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_strings_and_literals() {
        assert_eq!(quote_str("plain"), "plain");
        assert_eq!(quote_str("a'b'c"), "a''b''c");
        assert_eq!(quote_str(""), "");

        assert_eq!(sql_literal("plain"), "'plain'");
        assert_eq!(sql_literal("a'b"), "'a''b'");
        assert_eq!(sql_literal(""), "''");
    }

    #[test]
    fn quotes_paths() {
        assert_eq!(quote_path(Path::new("/tmp/o'hara/db")), "/tmp/o''hara/db");
        assert_eq!(quote_path(Path::new("simple.duckdb")), "simple.duckdb");
    }

    #[test]
    fn quotes_identifiers() {
        assert_eq!(quote_ident("my_table"), "\"my_table\"");
        assert_eq!(quote_ident("my\"table"), "\"my\"\"table\"");
        assert_eq!(quote_ident("a\"\"b"), "\"a\"\"\"\"b\"");
    }

    #[test]
    fn builds_qualified_identifiers() {
        assert_eq!(
            qualified_ident(&["objdb", "dataset_management", "datasets"]).unwrap(),
            "\"objdb\".\"dataset_management\".\"datasets\""
        );
        assert_eq!(
            qualified_ident(&["my\"db", "items"]).unwrap(),
            "\"my\"\"db\".\"items\""
        );
        assert!(qualified_ident::<&str>(&[]).is_err());
        assert!(qualified_ident(&["objdb", "   "]).is_err());
        assert!(qualified_ident(&["objdb", "bad\nname"]).is_err());
    }

    #[test]
    fn validates_non_empty_and_control_chars() {
        assert!(validate_non_empty("objdb", "alias").is_ok());
        assert!(validate_non_empty("   ", "alias").is_err());
        assert!(validate_non_empty("bad\nval", "alias").is_err());
        assert!(validate_no_control_chars("bad\0val", "field").is_err());
        assert!(validate_no_control_chars("", "field").is_ok());
    }
}
