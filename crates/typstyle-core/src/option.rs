//! Helpers for canonical formatter options.
//!
//! Option declarations live in `options.toml`; `cargo xtask generate-options` emits the
//! `Options` and `PartialOptions` structs plus the [`OptionEnum`] implementations used by
//! the generated CLI. UI metadata stays in the generated TypeScript, JSON, and Markdown
//! artifacts rather than in this crate.

/// String conversion for enum-valued options.
///
/// The generated CLI uses this trait to build `clap` value parsers without requiring
/// `ValueEnum` derives on library enums.
pub trait OptionEnum: Sized + 'static {
    /// Allowed wire values, in display order.
    const CHOICES: &'static [&'static str];

    /// Converts a wire value into the enum variant.
    fn from_choice(value: &str) -> Option<Self>;
}

/// An invalid resolved option value.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid value for `{field}`: {message}")]
pub struct OptionsError {
    /// The option key that failed validation.
    pub field: &'static str,
    /// A human-readable explanation.
    pub message: String,
}

impl OptionsError {
    /// Creates a validation error for the given option key.
    pub fn new(field: &'static str, message: impl Into<String>) -> Self {
        Self {
            field,
            message: message.into(),
        }
    }
}

/// Backwards-compatible alias for [`OptionsError`].
pub type ConfigError = OptionsError;
