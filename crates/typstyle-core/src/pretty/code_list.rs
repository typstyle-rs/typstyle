//! Conversion of delimited lists: code blocks, parenthesized nodes, arrays, dictionaries,
//! and parameter lists.

use itertools::Itertools;
use typst_syntax::{SyntaxKind, SyntaxNode, ast::*};

use super::{
    Context, Format, Mode, PrettyPrinter,
    layout::list::{ListStyle, ListStylist},
    prelude::*,
    style::FoldStyle,
    util::{has_comment_children, is_only_one_and},
};

impl<'a> Format<'a> for CodeBlock<'a> {
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.code_block_with_group(ctx, self, true)
    }
}

impl<'a> PrettyPrinter<'a> {
    /// Converts a code block, `{ ... }`.
    ///
    /// A block whose body is format-disabled is converted verbatim; a block can only
    /// fold when it holds at most one expression and no comments.
    ///
    /// With `group == false`, the boundary breaks are left for an enclosing group to
    /// decide. If-chains use this so that every immediate branch block shares one
    /// boundary-breaking decision.
    pub(super) fn code_block_with_group(
        &'a self,
        ctx: Context,
        block: CodeBlock<'a>,
        group: bool,
    ) -> ArenaDoc<'a> {
        if self
            .attr_store
            .is_format_disabled(block.body().to_untyped())
        {
            return self.verbatim(block.to_untyped());
        }

        let ctx = ctx.with_mode(Mode::Code);

        let mut nodes = vec![];
        for child in block.to_untyped().children() {
            if let Some(code) = child.cast::<Code>() {
                nodes.extend(code.to_untyped().children());
            } else {
                nodes.push(child);
            }
        }

        let can_fold =
            block.body().exprs().count() <= 1 && !has_comment_children(block.to_untyped());
        ListStylist::new(self)
            .disallow_front_comment()
            .with_fold_style(if can_fold {
                self.fold_style(ctx, block.to_untyped())
            } else {
                FoldStyle::Never
            })
            .keep_linebreak(self.config.blank_lines_upper_bound)
            .process_nodes::<Expr>(ctx, &nodes)
            .print_doc(ListStyle {
                separator: "",
                delim: ("{", "}"),
                add_delim_space: true,
                group_boundary: group,
                ..Default::default()
            })
    }
}

impl<'a> Format<'a> for Code<'a> {
    /// Converts the [`Expr`] children as a list, preserving the boundary trivia verbatim.
    ///
    /// Only used for partial format.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        let ctx = ctx.with_mode(Mode::Code);
        let children = self.to_untyped().children().as_slice();
        let Some(start) = children.iter().position(|node| node.is::<Expr>()) else {
            return p.verbatim(self.to_untyped());
        };
        let end = children.iter().rposition(|node| node.is::<Expr>()).unwrap() + 1;
        // Boundary trivia belongs to the surrounding statements. Preserve it verbatim
        // so comments and separators cannot move across the replacement boundary.
        let doc = ListStylist::new(p)
            .disallow_front_comment()
            .with_fold_style(FoldStyle::Never)
            .keep_linebreak(p.config.blank_lines_upper_bound)
            .process_slice::<Expr>(ctx, &children[start..end])
            .print_doc(ListStyle {
                separator: "",
                delim: ("", ""),
                tight_delim: true,
                no_indent: true,
                ..Default::default()
            });

        let boundary_doc = |nodes: &[SyntaxNode]| {
            let text = nodes.iter().map(SyntaxNode::full_text).join("");
            p.arena.multiline_text(text)
        };
        boundary_doc(&children[..start]) + doc + boundary_doc(&children[end..])
    }
}

impl<'a> Format<'a> for Parenthesized<'a> {
    /// Converts a parenthesized node, peeling layers whose delimiters are redundant.
    ///
    /// We do not care whether it is `Pattern` or `Expr`. It is safe to treat it as
    /// `Pattern`, since `Pattern` can be `Expr`.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        let ctx = ctx.with_mode(Mode::CodeCont);

        if let Pattern::Parenthesized(paren) = self.pattern()
            && !has_comment_children(self.to_untyped())
        {
            // Remove a layer of paren if no comment inside.
            return paren.format_unchecked(p, ctx);
        }

        // NOTE: This is a safe cast. The parentheses for patterns are all optional.
        // For safety, we don't remove parentheses around idents. See `paren-in-key.typ`.
        let expr = self.expr();
        let can_omit = (expr.is_literal()
            || matches!(
                expr.to_untyped().kind(),
                SyntaxKind::Array
                    | SyntaxKind::Dict
                    | SyntaxKind::Destructuring
                    | SyntaxKind::CodeBlock
                    | SyntaxKind::ContentBlock
            ))
            && !has_comment_children(self.to_untyped());

        ListStylist::new(p)
            .with_fold_style(p.fold_style(ctx, self.to_untyped()))
            .process_list::<Pattern>(ctx, self.to_untyped())
            .print_doc(ListStyle {
                separator: "",
                omit_delim_flat: can_omit,
                ..Default::default()
            })
    }
}

impl<'a> Format<'a> for Array<'a> {
    /// Converts an array, `(1, 2, 3)`.
    ///
    /// In math mode, we have `$fun(1, 2; 3, 4)$ == $fun(#(1, 2), #(3, 4))$`.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        let ctx = ctx.with_mode(Mode::CodeCont);

        // Whether the array has parens.
        // This is also used to determine whether we need to add a trailing comma.
        // Note that we should not strip trailing commas in math.
        let is_explicit = self
            .to_untyped()
            .children()
            .next()
            .is_some_and(|child| child.kind() == SyntaxKind::LeftParen);
        let ends_with_comma = !is_explicit
            && self
                .to_untyped()
                .children()
                .last()
                .is_some_and(|child| child.kind() == SyntaxKind::Comma);

        ListStylist::new(p)
            .with_fold_style(p.fold_style(ctx, self.to_untyped()))
            .keep_linebreak(p.config.blank_lines_upper_bound)
            .process_list::<ArrayItem>(ctx, self.to_untyped())
            .print_doc(ListStyle {
                add_trailing_sep_single: is_explicit,
                add_trailing_sep_always: ends_with_comma,
                delim: if is_explicit { ("(", ")") } else { ("", "") },
                tight_delim: !is_explicit,
                no_indent: !is_explicit,
                ..Default::default()
            })
    }
}

impl<'a> Format<'a> for Dict<'a> {
    /// Converts a dictionary, `(key: value, ...)`.
    ///
    /// A dictionary containing only spread items opens with `(:`.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        let ctx = ctx.with_mode(Mode::CodeCont);

        let all_spread = self.items().all(|item| matches!(item, DictItem::Spread(_)));

        ListStylist::new(p)
            .with_fold_style(p.fold_style(ctx, self.to_untyped()))
            .keep_linebreak(p.config.blank_lines_upper_bound)
            .process_list::<DictItem>(ctx, self.to_untyped())
            .print_doc(ListStyle {
                delim: (if all_spread { "(:" } else { "(" }, ")"),
                ..Default::default()
            })
    }
}

impl<'a> Format<'a> for Destructuring<'a> {
    /// Converts a destructuring pattern.
    ///
    /// A destructuring with a single pattern item is always folded and keeps a trailing
    /// separator, as in `(x,)`.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        let ctx = ctx.with_mode(Mode::CodeCont);

        let only_one_pattern = is_only_one_and(self.items(), |it| {
            matches!(*it, DestructuringItem::Pattern(_))
        });

        ListStylist::new(p)
            .with_fold_style(p.fold_style(ctx, self.to_untyped()))
            .keep_linebreak(p.config.blank_lines_upper_bound)
            .process_list::<DestructuringItem>(ctx, self.to_untyped())
            .always_fold_if(only_one_pattern)
            .print_doc(ListStyle {
                add_trailing_sep_single: only_one_pattern,
                ..Default::default()
            })
    }
}

impl<'a> PrettyPrinter<'a> {
    /// Converts a parameter list.
    ///
    /// For unnamed closures, the delimiters are omitted when there is exactly one simple
    /// positional parameter or placeholder.
    pub(super) fn params(
        &'a self,
        ctx: Context,
        params: Params<'a>,
        is_unnamed: bool,
    ) -> ArenaDoc<'a> {
        // SAFETY: The param must be simple if the parens is optional.
        let ctx = ctx.with_mode(Mode::CodeCont);

        let is_single_simple = is_unnamed
            && is_only_one_and(params.children(), |it| {
                matches!(
                    *it,
                    Param::Pos(Pattern::Normal(_)) | Param::Pos(Pattern::Placeholder(_))
                )
            });

        ListStylist::new(self)
            .with_fold_style(self.fold_style(ctx, params.to_untyped()))
            .keep_linebreak(self.config.blank_lines_upper_bound)
            .process_list::<Param>(ctx, params.to_untyped())
            .always_fold_if(is_single_simple)
            .print_doc(ListStyle {
                omit_delim_single: is_single_simple,
                ..Default::default()
            })
    }
}
