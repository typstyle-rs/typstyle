//! Conversion of operators, bindings, closures, control flow, and set/show rules.

use typst_syntax::{SyntaxKind, SyntaxNode, ast::*};

use super::{
    Context, Format, Mode, PrettyPrinter,
    layout::flow::{FlowItem, FlowStylist},
    prelude::*,
};
use crate::ext::{BoolExt, StrExt};

impl<'a> Format<'a> for Named<'a> {
    fn format(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.format_checked(ctx, self)
    }

    /// Converts a named pair, `name: value`, as found in dicts, arguments, and patterns.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        let mut seen_name = false;
        p.flow(ctx, self.to_untyped(), |ctx, child| {
            if child.kind() == SyntaxKind::Colon {
                FlowItem::tight_spaced(p.arena.text(":"))
            } else if let Some(expr) = child.cast::<Expr>() {
                // expr
                FlowItem::spaced_before(expr.format(p, ctx), seen_name.replace(true))
            } else if let Some(pattern) = child.cast::<Pattern>() {
                // pattern
                FlowItem::spaced(pattern.format(p, ctx))
            } else {
                FlowItem::none()
            }
        })
    }
}

impl<'a> Format<'a> for Keyed<'a> {
    /// Converts a keyed dictionary entry, `key: value`, where the key is an expression.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        let mut seen_key = false;
        p.flow(ctx, self.to_untyped(), |ctx, child| {
            if child.kind() == SyntaxKind::Colon {
                FlowItem::tight_spaced(p.arena.text(":"))
            } else if let Some(expr) = child.cast::<Expr>() {
                // key, expr
                FlowItem::spaced_before(expr.format(p, ctx), seen_key.replace(true))
            } else {
                FlowItem::none()
            }
        })
    }
}

impl<'a> Format<'a> for Spread<'a> {
    fn format(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.format_checked(ctx, self)
    }

    /// Converts a spread, `..expr`.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.flow(ctx, self.to_untyped(), |ctx, child| {
            if child.kind() == SyntaxKind::Dots {
                FlowItem::spaced_tight(p.arena.text(".."))
            } else if let Some(expr) = child.cast::<Expr>() {
                // expr, sink_ident, sink_expr
                FlowItem::tight_spaced(expr.format(p, ctx))
            } else {
                FlowItem::none()
            }
        })
    }
}

impl<'a> Format<'a> for Unary<'a> {
    /// Converts a unary expression.
    ///
    /// Only the keyword operator `not` takes a space before its operand.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        let is_op_keyword = self.op() == UnOp::Not;
        p.flow(ctx, self.to_untyped(), |ctx, child| {
            if UnOp::from_kind(child.kind()).is_some() {
                FlowItem::spaced_tight(p.trivia(child))
            } else if let Some(expr) = child.cast::<Expr>() {
                if is_op_keyword {
                    FlowItem::spaced(expr.format(p, ctx))
                } else {
                    FlowItem::tight_spaced(expr.format(p, ctx))
                }
            } else {
                FlowItem::none()
            }
        })
    }
}

impl<'a> Format<'a> for Binary<'a> {
    /// Converts a binary expression.
    ///
    /// Chainable operators are laid out via [`PrettyPrinter::binary_chain`]; assignments
    /// and break-suppressed contexts use a plain flow.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        // Layout every binary expression except assignment as chain.
        if !ctx.break_suppressed && is_chainable_binary(self) {
            return p.parenthesize_if_necessary(ctx, |ctx| p.binary_chain(ctx, self));
        }
        p.flow(ctx, self.to_untyped(), |ctx, child| {
            if BinOp::from_kind(child.kind()).is_some() {
                FlowItem::spaced(p.trivia(child))
            } else if let Some(expr) = child.cast::<Expr>() {
                FlowItem::spaced(expr.format(p, ctx))
            } else {
                FlowItem::none()
            }
        })
    }
}

impl<'a> Format<'a> for Closure<'a> {
    /// Converts a closure, such as `f(x) = body` or `x => body`.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        /// The next part of the closure to expect.
        enum LookAhead {
            /// The optional function name.
            Name,
            /// The parameter list.
            Params,
            /// The body expression.
            Body,
        }
        let is_named = self.name().is_some();
        let mut look_ahead = if is_named {
            LookAhead::Name
        } else {
            LookAhead::Params
        };
        p.flow(ctx, self.to_untyped(), |ctx, child| {
            if child.kind() == SyntaxKind::Eq {
                return FlowItem::spaced(p.arena.text("="));
            } else if child.kind() == SyntaxKind::Arrow {
                return FlowItem::spaced(p.arena.text("=>"));
            }
            match look_ahead {
                LookAhead::Name => {
                    if let Some(ident) = child.cast::<Ident>() {
                        look_ahead = LookAhead::Params;
                        return FlowItem::tight(ident.format(p, ctx));
                    }
                }
                LookAhead::Params => {
                    if let Some(params) = child.cast::<Params>() {
                        look_ahead = LookAhead::Body;
                        return FlowItem::tight_spaced(p.params(ctx, params, !is_named));
                    }
                }
                LookAhead::Body => {
                    if let Some(expr) = child.cast::<Expr>() {
                        let use_braces = if let Expr::Binary(binary) = expr {
                            !is_chainable_binary(binary)
                        } else {
                            true
                        };
                        return FlowItem::spaced(p.expr_with_optional_paren(ctx, expr, use_braces));
                    }
                }
            }
            FlowItem::none()
        })
    }
}

impl<'a> Format<'a> for LetBinding<'a> {
    /// Converts a `let` binding, with or without an initial value.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.flow(ctx, self.to_untyped(), |ctx, child| {
            if child.kind() == SyntaxKind::Eq {
                FlowItem::spaced(p.arena.text("="))
            } else if let Some(pattern) = child.cast::<Pattern>() {
                // Must try pattern before expr
                FlowItem::spaced(pattern.format(p, ctx))
            } else {
                FlowItem::none()
            }
        })
    }
}

impl<'a> Format<'a> for DestructAssignment<'a> {
    /// Converts a destructuring assignment, `pattern = value`.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.flow(ctx, self.to_untyped(), |ctx, child| {
            if child.kind() == SyntaxKind::Eq {
                FlowItem::spaced(p.arena.text("="))
            } else if let Some(pattern) = child.cast::<Pattern>() {
                // pattern
                FlowItem::spaced(pattern.format(p, ctx))
            } else if let Some(expr) = child.cast::<Expr>() {
                // value
                FlowItem::spaced(expr.format(p, ctx))
            } else {
                FlowItem::none()
            }
        })
    }
}

impl<'a> Format<'a> for ForLoop<'a> {
    /// Converts a `for` loop.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        /// The next part of the loop header to expect.
        enum LookAhead {
            /// The iterated pattern.
            Pattern,
            /// The iterable expression.
            Iterable,
            /// The body expression.
            Body,
        }
        let mut look_ahead = LookAhead::Pattern;
        p.flow(ctx, self.to_untyped(), |ctx, child| {
            match look_ahead {
                LookAhead::Pattern => {
                    if let Some(pattern) = child.cast::<Pattern>() {
                        look_ahead = LookAhead::Iterable;
                        return FlowItem::spaced(pattern.format(p, ctx));
                    }
                }
                LookAhead::Iterable => {
                    if let Some(expr) = child.cast::<Expr>() {
                        look_ahead = LookAhead::Body;
                        return FlowItem::spaced(p.expr_with_optional_paren(ctx, expr, false));
                    }
                }
                LookAhead::Body => {
                    if let Some(expr) = child.cast::<Expr>() {
                        return FlowItem::spaced(expr.format(p, ctx));
                    }
                }
            }
            FlowItem::none()
        })
    }
}

impl<'a> Format<'a> for SetRule<'a> {
    /// Converts a `set` rule.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.flow(ctx, self.to_untyped(), |ctx, child| {
            if let Some(expr) = child.cast::<Expr>() {
                // target or condition
                FlowItem::spaced(expr.format(p, ctx))
            } else if let Some(args) = child.cast::<Args>() {
                // args
                FlowItem::tight_spaced(p.args(ctx, args, |nodes| {
                    p.parenthesized_args_normal(ctx, args, nodes)
                }))
            } else {
                FlowItem::none()
            }
        })
    }
}

impl<'a> Format<'a> for ShowRule<'a> {
    /// Converts a `show` rule, `selector: transform`.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.flow(ctx, self.to_untyped(), |ctx, child| {
            if child.kind() == SyntaxKind::Colon {
                FlowItem::tight_spaced(p.arena.text(":"))
            } else if let Some(expr) = child.cast::<Expr>() {
                // selector or transform
                FlowItem::spaced(expr.format(p, ctx))
            } else {
                FlowItem::none()
            }
        })
    }
}

impl<'a> PrettyPrinter<'a> {
    /// Convert a flow-like structure with given item producer.
    #[inline]
    pub(super) fn flow(
        &'a self,
        ctx: Context,
        node: &'a SyntaxNode,
        producer: impl FnMut(Context, &'a SyntaxNode) -> FlowItem<'a>,
    ) -> ArenaDoc<'a> {
        self.flow_slice(ctx, node.children().as_slice(), producer)
    }

    /// Converts a slice of nodes as a flow with the given item producer.
    ///
    /// Keywords, comments, and `#` are handled here; everything else is delegated to
    /// `producer`, which receives the effective context of the current child. The
    /// line break after a line comment is deferred to the next non-comment child.
    /// Children must retain source order and intervening trivia so attached code
    /// terminators can be distinguished from math row separators.
    #[inline]
    pub(super) fn flow_slice(
        &'a self,
        ctx: Context,
        children: &'a [SyntaxNode],
        mut producer: impl FnMut(Context, &'a SyntaxNode) -> FlowItem<'a>,
    ) -> ArenaDoc<'a> {
        self.flow_slice_impl(ctx, children, &mut producer)
    }

    // Using dyn trait object for producer to avoid monomorphization bloat.
    #[inline(never)]
    fn flow_slice_impl(
        &'a self,
        ctx: Context,
        children: &'a [SyntaxNode],
        producer: &mut dyn FnMut(Context, &'a SyntaxNode) -> FlowItem<'a>,
    ) -> ArenaDoc<'a> {
        let mut flow = FlowStylist::new(self);
        let mut children = children.iter().peekable();
        while let Some(child) = children.next() {
            match child.kind() {
                kind if kind.is_keyword()
                    && !matches!(kind, SyntaxKind::None | SyntaxKind::Auto) =>
                {
                    flow.push_doc(self.arena.text(child.leaf_text().as_str()), true, true);
                }
                SyntaxKind::LineComment => {
                    flow.push_comment(self.comment(child), false);
                    // Consume next linebreak if present
                    if let Some(linebreak) = children.next_if(|next| {
                        next.kind() == SyntaxKind::Space && next.leaf_text().has_linebreak()
                    }) {
                        let _ = producer(ctx, linebreak).0; // Let the producer know about the linebreak
                        flow.push_doc(self.arena.hard_line(), false, false);
                        flow.enter_new_line();
                    }
                }
                SyntaxKind::BlockComment => {
                    flow.push_comment(self.comment(child), true);
                }
                SyntaxKind::Hash => {
                    flow.push_doc(self.arena.text("#"), true, false);
                    // Must follow with a code expression
                    let child_ctx = ctx.with_mode(Mode::Code);
                    let Some(child) = children.next() else {
                        break; // Unreachable when syntax is valid
                    };
                    let item = producer(child_ctx, child);
                    let Some(repr) = item.0 else {
                        continue;
                    };
                    flow.push_doc(repr.doc, repr.space_before, repr.space_after);
                    if children
                        .next_if(|next| next.kind() == SyntaxKind::Semicolon)
                        .is_some()
                    {
                        flow.push_doc(self.arena.text(";"), false, false);
                    }
                }
                _ => {
                    if let Some(repr) = producer(ctx, child).0 {
                        flow.push_doc(repr.doc, repr.space_before, repr.space_after);
                    }
                }
            }
        }
        flow.into_doc()
    }

    /// Convert nodes with only keywords, exprs (followed by space), and comments.
    pub(super) fn expr_flow(&'a self, ctx: Context, node: &'a SyntaxNode) -> ArenaDoc<'a> {
        self.flow(ctx, node, |ctx, child| {
            if let Some(expr) = child.cast::<Expr>() {
                FlowItem::spaced(expr.format(self, ctx))
            } else {
                FlowItem::none()
            }
        })
    }
}

/// Returns whether a binary expression is chainable.
///
/// A binary expression is considered chainable if its operator precedence is
/// higher than that of the assignment operator. This is used to determine if the
/// expression should be laid out as a chain of binary operations.
fn is_chainable_binary(binary: Binary<'_>) -> bool {
    binary.op().precedence() > BinOp::Assign.precedence()
}
