//! Conversion of module imports and their item lists.

use std::collections::HashSet;

use typst_syntax::{SyntaxKind, SyntaxNode, ast::*};

use super::{
    Context, Format, PrettyPrinter,
    layout::{
        flow::FlowItem,
        list::{ListStyle, ListStylist},
    },
    prelude::*,
};
use crate::kind::SyntaxKindExt;

impl<'a> Format<'a> for ModuleImport<'a> {
    /// Converts a module import, `#import "source": items`.
    ///
    /// The source part is converted as a flow; the items, if any, are appended after a
    /// space.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        // ImportItems are optional and may be wrapped in parentheses.
        let nodes = self.to_untyped().children().as_slice();

        // Find the index where import items start (either at a left parenthesis or directly as ImportItems).
        let divider_index = nodes
            .iter()
            .position(|node| {
                node.kind() == SyntaxKind::LeftParen || node.kind() == SyntaxKind::ImportItems
            })
            .unwrap_or(nodes.len());

        // Split nodes into the prefix and import items parts.
        let import_items_part = &nodes[divider_index..];
        let prefix_part =
            if divider_index > 0 && nodes[divider_index - 1].kind() == SyntaxKind::Space {
                // Remove the trailing space from the prefix.
                &nodes[..divider_index - 1]
            } else {
                &nodes[..divider_index]
            };

        // Convert the prefix section.
        let prefix_doc = p.flow_slice(ctx, prefix_part, |ctx, child| {
            match child.kind() {
                SyntaxKind::Colon => FlowItem::tight_spaced(p.arena.text(":")),
                SyntaxKind::Star => FlowItem::spaced(p.arena.text("*")), // wildcard import
                _ => {
                    if let Some(ident) = child.cast::<Ident>() {
                        // new_name
                        FlowItem::spaced(ident.format(p, ctx))
                    } else if let Some(expr) = child.cast::<Expr>() {
                        // source
                        FlowItem::spaced(expr.format(p, ctx))
                    } else {
                        FlowItem::none()
                    }
                }
            }
        });

        // If there are no import items, return the prefix.
        if import_items_part.is_empty() {
            return prefix_doc;
        }

        // Flatten and collect the import item nodes.
        let mut import_items_nodes = vec![];
        for node in import_items_part.iter() {
            if let Some(items) = node.cast::<ImportItems>() {
                import_items_nodes.extend(items.to_untyped().children());
            } else {
                import_items_nodes.push(node);
            }
        }
        if import_items_nodes.is_empty() {
            return prefix_doc;
        }

        let import_items_doc = p.import_items(ctx, import_items_nodes);
        prefix_doc + space() + import_items_doc
    }
}

impl<'a> Format<'a> for ImportItemPath<'a> {
    fn format(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.format_checked(ctx, self)
    }

    /// Converts an import item path, `a.b.c`.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.flow(ctx, self.to_untyped(), |_ctx, child| {
            if child.kind() == SyntaxKind::Dot {
                FlowItem::tight(p.arena.text("."))
            } else if let Some(ident) = child.cast::<Ident>() {
                FlowItem::tight(p.trivia(ident.to_untyped()))
            } else {
                FlowItem::none()
            }
        })
    }
}

impl<'a> Format<'a> for RenamedImportItem<'a> {
    fn format(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.format_checked(ctx, self)
    }

    /// Converts a renamed import item, `path as new_name`.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.flow(ctx, self.to_untyped(), |ctx, child| {
            if let Some(path) = child.cast::<ImportItemPath>() {
                FlowItem::spaced(path.format_unchecked(p, ctx))
            } else if let Some(ident) = child.cast::<Ident>() {
                FlowItem::spaced(ident.format(p, ctx))
            } else {
                FlowItem::none()
            }
        })
    }
}

impl<'a> PrettyPrinter<'a> {
    /// Converts the import items after the colon as a list, sorted when configured.
    fn import_items(
        &'a self,
        ctx: Context,
        mut import_items_nodes: Vec<&'a SyntaxNode>,
    ) -> ArenaDoc<'a> {
        // Sort import items if the configuration allows it.
        // The sorting is only applied if all nodes are not comments and if there are no duplicate names.
        if self.config.reorder_import_items
            && import_items_nodes
                .iter()
                .all(|node| !node.kind().is_comment())
            && check_import_name_duplication(&import_items_nodes)
        {
            // Sort import items by their text representation.
            import_items_nodes.sort_by_key(|&node| node.full_text());
        }
        // Note that `ImportItem` does not implement `AstNode`.
        ListStylist::new(self)
            .process_nodes_with(
                ctx,
                &import_items_nodes,
                &mut |ctx, child| match child.kind() {
                    SyntaxKind::RenamedImportItem => child
                        .cast::<RenamedImportItem>()
                        .map(|item| item.format(self, ctx)),
                    SyntaxKind::ImportItemPath => child
                        .cast::<ImportItemPath>()
                        .map(|item| item.format(self, ctx)),
                    _ => Option::None,
                },
            )
            .print_doc(ListStyle {
                omit_delim_flat: true,
                omit_delim_empty: true,
                soft_break: true,
                ..Default::default()
            })
    }
}

/// Check for duplicate import names in the given import items nodes.
/// Returns `true` if no duplicates are found, `false` otherwise.
fn check_import_name_duplication(import_items_nodes: &[&SyntaxNode]) -> bool {
    let mut seen = HashSet::new();
    for node in import_items_nodes.iter() {
        let name = match node.kind() {
            SyntaxKind::ImportItemPath => node.cast::<ImportItemPath>().unwrap().name().as_str(),
            SyntaxKind::RenamedImportItem => node
                .cast::<RenamedImportItem>()
                .unwrap()
                .new_name()
                .as_str(),
            _ => continue,
        };
        if !seen.insert(name) {
            return false; // Duplicate found
        }
    }
    true // No duplicates found
}
