//! Conversion of `if` conditionals and their `else if` chains.

use typst_syntax::ast::*;

use super::{Context, Format, PrettyPrinter, layout::flow::FlowItem, prelude::*};

impl<'a> Format<'a> for Conditional<'a> {
    /// Converts a conditional.
    ///
    /// An if-else chain whose immediate branch bodies are all formattable code blocks
    /// is laid out as one group, so every branch boundary breaks together. Any other
    /// conditional uses a plain flow, keeping each block's own boundary decision. The
    /// fallback also covers the direct `else if` spine, so a code-only suffix of a
    /// mixed or format-disabled chain is not grouped on its own.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        let group = p.is_code_block_if_chain(ctx, self);
        let doc = p.conditional_flow(ctx, self, group);
        if group { doc.group() } else { doc }
    }
}

impl<'a> PrettyPrinter<'a> {
    /// Returns whether `cond` is an if-else chain whose immediate branch bodies are
    /// all formattable code blocks, so the chain can share one boundary-breaking
    /// decision.
    fn is_code_block_if_chain(&self, ctx: Context, cond: Conditional<'a>) -> bool {
        // A bare `if` has no sibling block whose boundary could be shared.
        if ctx.break_suppressed || cond.else_body().is_none() {
            return false;
        }

        let mut cond = cond;
        loop {
            if self.attr_store.is_format_disabled(cond.to_untyped()) {
                return false;
            }
            let Expr::CodeBlock(block) = cond.if_body() else {
                return false;
            };
            if !self.can_share_block_boundary(block) {
                return false;
            }
            match cond.else_body() {
                // A chain without a terminal `else` still has sibling branches.
                None => return true,
                Some(Expr::Conditional(next)) => cond = next,
                Some(Expr::CodeBlock(block)) => return self.can_share_block_boundary(block),
                Some(_) => return false,
            }
        }
    }

    /// Returns whether a block can join a chain-level boundary decision: its own
    /// formatting must not be disabled, since verbatim source could contain breaks.
    fn can_share_block_boundary(&self, block: CodeBlock<'a>) -> bool {
        let attrs = &self.attr_store;
        !attrs.is_format_disabled(block.to_untyped())
            && !attrs.is_format_disabled(block.body().to_untyped())
    }

    /// Converts a conditional and its direct `else if` spine.
    ///
    /// With `group_blocks`, every branch block defers its boundary breaks to the
    /// enclosing chain group. Without it, blocks keep their own groups, as a
    /// mixed or format-disabled chain must not group a later suffix independently.
    fn conditional_flow(
        &'a self,
        ctx: Context,
        cond: Conditional<'a>,
        group_blocks: bool,
    ) -> ArenaDoc<'a> {
        /// Which expression of the conditional comes next.
        #[derive(Clone, Copy)]
        enum Part {
            Condition,
            IfBody,
            ElseBody,
        }

        let mut part = Part::Condition;
        self.flow(ctx, cond.to_untyped(), |ctx, child| {
            let Some(expr) = child.cast::<Expr>() else {
                return FlowItem::none();
            };
            let doc = match part {
                Part::Condition => {
                    part = Part::IfBody;
                    expr.format(self, ctx)
                }
                Part::IfBody => {
                    part = Part::ElseBody;
                    self.branch_expr(ctx, expr, group_blocks)
                }
                Part::ElseBody => match expr {
                    // The direct spine is traversed here so the fallback decision
                    // reaches every `else if`; checked formatting still applies.
                    Expr::Conditional(next) => self
                        .check_disabled(expr.to_untyped())
                        .unwrap_or_else(|| self.conditional_flow(ctx, next, group_blocks)),
                    _ => self.branch_expr(ctx, expr, group_blocks),
                },
            };
            FlowItem::spaced(doc)
        })
    }

    /// Converts a branch expression, sharing its block boundary when the chain allows.
    fn branch_expr(&'a self, ctx: Context, expr: Expr<'a>, group_blocks: bool) -> ArenaDoc<'a> {
        if group_blocks && let Expr::CodeBlock(block) = expr {
            self.code_block_with_group(ctx, block, false)
        } else {
            expr.format(self, ctx)
        }
    }
}
