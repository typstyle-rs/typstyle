//! Shared imports and aliases used across the pretty-printing modules.

pub(super) use crate::pep::combinators::{hard_line, soft_line_or_space, space, weak_space};
pub use crate::pep::{Arena, Doc, IntoDoc};

/// A pretty document allocated in the printer's [`Arena`].
pub type ArenaDoc<'a> = Doc<'a>;
