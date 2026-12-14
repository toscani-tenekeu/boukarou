//! Port of `server/errors.ts` (and `LxdError` of lxd.ts): the errors a route can answer with.
//! The dispatcher in `http.rs` turns them into `{ error, code }` with the status, translated by `x-lang`.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpError {
    pub status: u16,
    pub message: String,
    pub code: String,
}

impl HttpError {
    pub fn new(status: u16, message: impl Into<String>, code: impl Into<String>) -> Self {
        HttpError {
            status,
            message: message.into(),
            code: code.into(),
        }
    }

    /// The answer to anything unexpected: 500 "Something went wrong on the server.".
    pub fn server() -> Self {
        HttpError::new(500, SERVER_MESSAGE, "server")
    }
}

pub const SERVER_MESSAGE: &str = "Something went wrong on the server.";

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for HttpError {}

/// A failed `lxc` call. Its message is shown to the user, as the TypeScript did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LxdError(pub String);

impl fmt::Display for LxdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LxdError {}

impl From<LxdError> for HttpError {
    fn from(e: LxdError) -> Self {
        HttpError::new(502, e.0, "lxd")
    }
}

impl From<rusqlite::Error> for HttpError {
    fn from(e: rusqlite::Error) -> Self {
        tracing::error!("database: {e}");
        HttpError::server()
    }
}

pub type ApiResult<T> = Result<T, HttpError>;
