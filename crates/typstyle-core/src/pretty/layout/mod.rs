//! Generic layout engines that the converters drive.
//!
//! Each submodule provides a stylist that collects items and trivia, then prints
//! them into one document, applying folding, spacing, and comment handling.

pub mod chain;
pub mod flow;
pub mod list;
pub mod plain;
pub mod table;

use typst_syntax::SyntaxNode;

use crate::pretty::{Context, Format, PrettyPrinter, prelude::*};

/// Signature of a stateless per-item converter callback.
pub(super) type ItemFn<'a> =
    fn(&'a PrettyPrinter<'a>, Context, &'a SyntaxNode) -> Option<ArenaDoc<'a>>;

/// Casts `node` to `T` and formats it, without monomorphizing the calling loop.
pub(super) fn format_item<'a, T: Format<'a>>(
    printer: &'a PrettyPrinter<'a>,
    ctx: Context,
    node: &'a SyntaxNode,
) -> Option<ArenaDoc<'a>> {
    node.cast::<T>().map(|item| item.format(printer, ctx))
}
