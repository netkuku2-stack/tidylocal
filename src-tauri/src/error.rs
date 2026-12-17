//! Typed backend errors shared by GUI commands, MCP and local storage.
//!
//! Tauri serializes this as `{ code, message }`; the frontend normalizes both
//! that shape and plain strings, so existing error handling keeps working.

use std::fmt;

use rusqlite::Error as SqliteError;
use serde::ser::{Serialize, SerializeStruct, Serializer};

#[derive(Debug)]
pub enum TidyError {
    Io(std::io::Error),
    Db(SqliteError),
    Ai(String),
    Mcp(String),
    PathEscape(String),
    Cancelled,
    Other {
        code: &'static str,
        message: String,
    },
}

impl TidyError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io(_) => "io",
            Self::Db(_) => "database",
            Self::Ai(_) => "analysis",
            Self::Mcp(_) => "mcp",
            Self::PathEscape(_) => "path_escape",
            Self::Cancelled => "cancelled",
            Self::Other { code, .. } => code,
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::Io(error) => error.to_string(),
            Self::Db(error) => error.to_string(),
            Self::Ai(message) | Self::Mcp(message) | Self::PathEscape(message) => message.clone(),
            Self::Cancelled => crate::commands::scan::CANCELLED_MESSAGE.to_string(),
            Self::Other { message, .. } => message.clone(),
        }
    }

    pub fn other(code: &'static str, message: impl Into<String>) -> Self {
        Self::Other {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for TidyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message())
    }
}

impl std::error::Error for TidyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Db(error) => Some(error),
            _ => None,
        }
    }
}

impl Serialize for TidyError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_struct("TidyError", 2)?;
        state.serialize_field("code", self.code())?;
        state.serialize_field("message", &self.message())?;
        state.end()
    }
}

impl From<std::io::Error> for TidyError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<SqliteError> for TidyError {
    fn from(error: SqliteError) -> Self {
        Self::Db(error)
    }
}

impl From<serde_json::Error> for TidyError {
    fn from(error: serde_json::Error) -> Self {
        Self::other("serialization", error.to_string())
    }
}

impl From<keyring::Error> for TidyError {
    fn from(error: keyring::Error) -> Self {
        Self::other("keychain", error.to_string())
    }
}

// Staged migration: modules still returning String can use `?` while each
// module is converted one commit at a time.
impl From<TidyError> for String {
    fn from(error: TidyError) -> Self {
        error.message()
    }
}

// Staged migration in the other direction: migrated callers can use `?` on
// modules that still return String until every module is converted.
impl From<String> for TidyError {
    fn from(message: String) -> Self {
        Self::other("internal", message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_as_code_and_message() {
        let error = TidyError::PathEscape("outside root".to_string());
        let value = serde_json::to_value(&error).expect("serialization succeeds in test");
        assert_eq!(value["code"], "path_escape");
        assert_eq!(value["message"], "outside root");
    }

    #[test]
    fn cancellation_uses_shared_message() {
        assert_eq!(
            TidyError::Cancelled.to_string(),
            crate::commands::scan::CANCELLED_MESSAGE
        );
    }
}
