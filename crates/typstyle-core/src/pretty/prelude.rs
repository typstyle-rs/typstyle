//! Shared imports and aliases used across the pretty-printing modules.

pub(super) use prettyless::combinators::{hard_line, soft_line_or_space, space, weak_space};
pub use prettyless::{Arena, DocAllocator, DocBuilder};

/// A pretty document allocated in the printer's [`Arena`].
pub type ArenaDoc<'a> = DocBuilder<'a, Arena<'a>>;
