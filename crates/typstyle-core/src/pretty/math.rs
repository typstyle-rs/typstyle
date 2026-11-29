//! Formats equations and math constructs: delimited groups, attachments, primes,
//! fractions, and roots.

use typst_syntax::{SyntaxKind, SyntaxNode, ast::*};

use super::{
    Context, Format, Mode, PrettyPrinter,
    context::AlignMode,
    layout::{
        flow::FlowItem,
        list::{ListStyle, ListStylist},
    },
    prelude::*,
    style::{FoldStyle, is_multiline_flavored},
};
use crate::{ext::StrExt, kind::SyntaxKindExt};

impl<'a> Format<'a> for Equation<'a> {
    /// Converts an equation `$ ... $` as a `$`-delimited list of math lines.
    ///
    /// Inline equations always stay on one line and their content never aligns. When an
    /// inline equation ends with a linebreak, the space before the closing `$` is kept
    /// so the two are not glued together.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        // Preserved equations are copied exactly; the enclosing layout may move the
        // opening line but never rewrites the equation's own text.
        if p.config.math_formatting.preserves_body() {
            return p.verbatim(self.to_untyped());
        }

        /// Returns whether the equation ends with a linebreak and a space before the
        /// closing `$`, as in `$ x \ $`.
        fn has_trailing_linebreak(equation: Equation) -> bool {
            (equation.to_untyped().children().nth_back(1))
                .is_some_and(|it| it.kind() == SyntaxKind::Space)
                && (equation.to_untyped().children().nth_back(2)).is_some_and(|it| {
                    it.cast::<Math>().is_some_and(|math| {
                        (math.to_untyped().children().last())
                            .is_some_and(|it| it.kind() == SyntaxKind::Linebreak)
                    })
                })
        }

        let ctx = ctx.with_mode(Mode::Math);

        let is_block = self.block();

        let mut convert_math_padded = |ctx: Context, child: &'a SyntaxNode| {
            let math = child.cast::<Math>()?;
            if math.to_untyped().children().len() == 0 {
                return Option::None;
            }
            let ctx = if is_block {
                ctx
            } else {
                ctx.aligned(AlignMode::Never)
            };
            let body = math.format(p, ctx);
            let body = if !is_block && has_trailing_linebreak(self) {
                body + space()
            } else {
                body
            };
            Some(body)
        };

        let fold_style = if !is_block || ctx.break_suppressed {
            FoldStyle::Always
        } else if is_multiline_flavored(self.to_untyped()) {
            FoldStyle::Never
        } else {
            FoldStyle::Fit
        };
        ListStylist::new(p)
            .with_fold_style(fold_style)
            .process_list_with(ctx, self.to_untyped(), &mut convert_math_padded)
            .print_doc(ListStyle {
                separator: "",
                delim: ("$", "$"),
                add_delim_space: is_block,
                tight_delim: !is_block,
                ..Default::default()
            })
    }
}

impl<'a> Format<'a> for Math<'a> {
    /// Converts a math node.
    ///
    /// Breaks are suppressed inside math; an aligned-grid layout is attempted before
    /// falling back to converting the children in order.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        let ctx = ctx.suppress_breaks();
        if let Some(res) = p.try_math_aligned(ctx, self) {
            return res;
        }
        p.math_children(ctx, self.to_untyped().children())
    }
}

impl<'a> PrettyPrinter<'a> {
    /// Converts a sequence of math children, switching to [`Mode::Code`] after a `#`.
    ///
    /// Spaces and comments are converted as usual; any other node (e.g., delimiters) is
    /// emitted verbatim.
    pub(super) fn math_children(
        &'a self,
        ctx: Context,
        math_children: impl Iterator<Item = &'a SyntaxNode>,
    ) -> ArenaDoc<'a> {
        let mut doc = self.arena.nil();
        let mut peek_hash = false;
        for node in math_children {
            let at_hash = peek_hash;
            peek_hash = false;
            if let Some(expr) = node.cast::<Expr>() {
                let ctx = ctx.with_mode_if(Mode::Code, at_hash);
                doc += expr.format(self, ctx);
            } else if let Some(space) = node.cast::<Space>() {
                doc += space.format(self, ctx);
            } else if node.kind() == SyntaxKind::Hash {
                doc += "#";
                peek_hash = true;
            } else if node.kind().is_comment() {
                doc += self.comment(node);
            } else {
                // may be LeftParen, RightParen
                doc += self.trivia(node);
            }
        }
        doc
    }
}

impl<'a> Format<'a> for MathDelimited<'a> {
    /// Converts a math group enclosed in delimiters, such as `( ... )`.
    ///
    /// Spaces in the body are never made breakable; a source linebreak stays a hard
    /// line. The inner math aligns only when the source has a linebreak after the
    /// opening and a space before the closing delimiter.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        let mut inner_nodes = self.to_untyped().children().as_slice();
        inner_nodes = &inner_nodes[1..inner_nodes.len() - 1];

        let mut has_open_linebreak = false;
        let mut has_close_space = false;
        let open_space = if let Some((first, rest)) = inner_nodes.split_first() {
            if first.kind() == SyntaxKind::Space {
                inner_nodes = rest;
                if first.leaf_text().has_linebreak() {
                    has_open_linebreak = true;
                    p.arena.hard_line()
                } else {
                    p.arena.space()
                }
            } else {
                p.arena.nil()
            }
        } else {
            p.arena.nil()
        };
        let close_space = if let Some((last, rest)) = inner_nodes.split_last() {
            if last.kind() == SyntaxKind::Space {
                has_close_space = true;
                inner_nodes = rest;
                p.space(ctx, last)
            } else {
                p.arena.nil()
            }
        } else {
            p.arena.nil()
        };
        let body = p.flow_slice(ctx, inner_nodes, |ctx, node| {
            if let Some(math) = node.cast::<Math>() {
                let ctx = ctx.aligned(if has_open_linebreak && has_close_space {
                    AlignMode::Inner
                } else {
                    AlignMode::Never
                });
                FlowItem::tight(math.format(p, ctx))
            } else if node.kind() == SyntaxKind::Space {
                // We can not arbitrarily break line here, as it may become ugly.
                FlowItem::tight(p.space(ctx, node))
            } else {
                FlowItem::none()
            }
        });
        let open = self.open().format(p, ctx);
        let close = self.close().format(p, ctx);
        (p.indent(open_space + body) + close_space).enclose(open, close)
    }
}

impl<'a> Format<'a> for MathAttach<'a> {
    /// Converts a math attachment, such as `x_1^2`.
    ///
    /// An underscore directly after a hash-prefixed expression gets a leading space, so
    /// it is not parsed as part of the preceding identifier.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        let mut previous_code_expr = false;
        p.flow(ctx, self.to_untyped(), |ctx, node| {
            if let Some(expr) = node.cast::<Expr>() {
                previous_code_expr = ctx.mode.is_code();
                FlowItem::tight(expr.format(p, ctx))
            } else if node.kind() == SyntaxKind::Underscore {
                FlowItem::tight(p.literal(if std::mem::take(&mut previous_code_expr) {
                    " _"
                } else {
                    "_"
                }))
            } else if node.kind() == SyntaxKind::Hat {
                previous_code_expr = false;
                FlowItem::tight(p.literal("^"))
            } else {
                FlowItem::none()
            }
        })
    }
}

impl<'a> Format<'a> for MathPrimes<'a> {
    /// Converts math primes as a run of apostrophes matching the count.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, _ctx: Context) -> ArenaDoc<'a> {
        p.arena.text("'".repeat(self.count()))
    }
}

impl<'a> Format<'a> for MathFrac<'a> {
    /// Converts a fraction, keeping spaces between the slash and its operands.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.flow(ctx, self.to_untyped(), |ctx, node| {
            if let Some(expr) = node.cast::<Expr>() {
                FlowItem::spaced(expr.format(p, ctx))
            } else if let Some(space) = node.cast::<Space>() {
                FlowItem::tight(space.format(p, ctx))
            } else {
                FlowItem::tight(p.trivia(node))
            }
        })
    }
}

impl<'a> Format<'a> for MathRoot<'a> {
    /// Converts a root expression, emitting its children tightly and dropping spaces.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.flow(ctx, self.to_untyped(), |ctx, node| {
            if let Some(expr) = node.cast::<Expr>() {
                FlowItem::tight(expr.format(p, ctx))
            } else if node.kind() == SyntaxKind::Space {
                FlowItem::none()
            } else {
                FlowItem::tight(p.trivia(node))
            }
        })
    }
}
