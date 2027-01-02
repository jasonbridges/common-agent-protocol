//! Typed errors for the CAP broker pure protocol core.

use thiserror::Error;

/// Closed error type returned when validating or decoding broker commands.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum BrokerError {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("{0}")]
    Message(String),
}

impl BrokerError {
    pub fn msg(text: impl Into<String>) -> Self {
        Self::Message(text.into())
    }
}
