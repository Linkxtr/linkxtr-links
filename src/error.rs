//! Structured error types for link management, redirect resolution, storage, and caching.

use thiserror::Error;

/// Errors returned by link operations, redirect validation, storage backends, and caching.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LinkError {
    /// No active (non-deleted) short link matched the requested slug.
    #[error("Short link not found for slug: {0}")]
    NotFound(String),

    /// The short link is paused, archived, or past its `expires_at` timestamp.
    #[error("This short link has expired or is inactive.")]
    Expired,

    /// The short link has reached or exceeded its configured `max_clicks` cap.
    #[error("This short link has reached its maximum click limit.")]
    LimitReached,

    /// The short link is password-protected and requires session verification.
    #[error("Password required to access this destination.")]
    PasswordRequired,

    /// The submitted password did not match the link's stored password hash.
    #[error("Invalid password.")]
    InvalidPassword,

    /// A short link or campaign slug is empty or contains invalid characters.
    #[error("Invalid slug `{0}`; expected non-empty ASCII alphanumeric, `_`, or `-`")]
    InvalidSlug(String),

    /// A destination URL could not be parsed or uses an unsupported format.
    #[error("Invalid destination URL `{0}`")]
    InvalidUrl(String),

    /// A link or campaign with the same unique slug already exists.
    #[error("Duplicate slug `{0}`")]
    DuplicateSlug(String),

    /// An enum string or integer could not be parsed into a valid variant.
    #[error("Invalid {kind} value `{value}`")]
    InvalidEnum {
        /// Name of the enum type.
        kind: &'static str,
        /// Unrecognized raw value.
        value: String,
    },

    /// A persistence backend operation failed.
    #[error("Link storage error: {0}")]
    Storage(String),

    /// A cache backend operation failed.
    #[error("Link cache error: {0}")]
    Cache(String),

    /// Invalid or missing configuration value.
    #[error("Link configuration error: {0}")]
    Config(String),
}

impl LinkError {
    /// Maps this domain error to the corresponding HTTP status code per `SPEC.md`.
    #[must_use]
    pub const fn http_status(&self) -> u16 {
        match self {
            Self::NotFound(_) => 404,
            Self::Expired | Self::LimitReached => 410,
            Self::PasswordRequired | Self::InvalidPassword => 403,
            Self::InvalidSlug(_)
            | Self::InvalidUrl(_)
            | Self::DuplicateSlug(_)
            | Self::InvalidEnum { .. } => 422,
            Self::Storage(_) | Self::Cache(_) | Self::Config(_) => 500,
        }
    }
}
