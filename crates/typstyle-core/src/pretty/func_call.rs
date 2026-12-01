//! Conversion of function calls and their argument lists.

use itertools::Itertools;
use typst_syntax::{SyntaxKind, SyntaxNode, ast::*};

use super::{
    Context, Format, Mode, PrettyPrinter,
    context::AlignMode,
    layout::{
        flow::FlowItem,
        list::{ListStyle, ListStylist},
        plain::PlainStylist,
    },
    prelude::*,
    style::FoldStyle,
    table,
};
use crate::{ext::StrExt, pretty::args};

impl<'a> Format<'a> for FuncCall<'a> {
    /// Converts a function call, `callee(args)`.
    ///
    /// Calls with a field-access callee are first tried as dot chains; in
    /// [`Mode::Math`], the arguments use math layout.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        if self.callee().to_untyped().kind() == SyntaxKind::FieldAccess
            && let Some(res) = p.try_dot_chain(ctx, self.to_untyped())
        {
            return res;
        }
        self.callee().format(p, ctx)
            + if ctx.mode.is_math() {
                p.args_in_math(ctx, self.args())
            } else {
                p.func_args(ctx, self)
            }
    }
}

impl<'a> Format<'a> for MathCall<'a> {
    /// Converts a math call, converting its callee verbatim and its args as math args.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.verbatim(self.callee().to_untyped()) + p.math_args(ctx, self.args().to_untyped())
    }
}

impl<'a> PrettyPrinter<'a> {
    /// Converts the arguments of a function call.
    ///
    /// Parenthesized arguments go through [`Self::parenthesized_args_of_func`],
    /// which also considers table layout.
    pub(super) fn func_args(&'a self, ctx: Context, func_call: FuncCall<'a>) -> ArenaDoc<'a> {
        self.args(ctx, func_call.args(), |nodes| {
            self.parenthesized_args_of_func(ctx, func_call, nodes)
        })
    }

    /// The most thorough converter for parenthesized args, considering tables.
    fn parenthesized_args_of_func(
        &'a self,
        ctx: Context,
        func_call: FuncCall<'a>,
        paren_nodes: &'a [SyntaxNode],
    ) -> ArenaDoc<'a> {
        if table::is_table(func_call) {
            if let Some(table) = self.try_table(ctx, func_call, paren_nodes) {
                table
            } else {
                self.parenthesized_args_as_list(ctx, paren_nodes)
            }
        } else {
            self.parenthesized_args_normal(ctx, func_call.args(), paren_nodes)
        }
    }

    /// Converts the arguments of a call, split into parenthesized and trailing nodes.
    ///
    /// `parenthesized_nodes_handler` converts the nodes enclosed by the parentheses; an
    /// empty argument list emits `()`, and no parentheses at all emit nothing.
    pub(super) fn args(
        &'a self,
        ctx: Context,
        args: Args<'a>,
        parenthesized_nodes_handler: impl FnOnce(&'a [SyntaxNode]) -> ArenaDoc<'a>,
    ) -> ArenaDoc<'a> {
        let (paren_nodes, trailing_nodes) = args::split_paren_args(args);

        // 1) parenthesized args (if any)
        let paren_doc = match paren_nodes {
            [] | [_] => self.arena.nil(),    // no parentheses at all
            [_, _] => self.arena.text("()"), // exactly `(` `)` → emit "()"
            [_, inner @ .., _] => parenthesized_nodes_handler(inner), // at least one element between the parens
        };

        // 2) trailing content args (whatever comes after `)`)
        let trailing_doc = self.trailing_content_args(ctx, trailing_nodes);

        paren_doc + trailing_doc
    }

    /// Handle additional content blocks
    fn trailing_content_args(&'a self, ctx: Context, nodes: &'a [SyntaxNode]) -> ArenaDoc<'a> {
        self.arena.concat(
            nodes
                .iter()
                .filter_map(|node| node.cast::<ContentBlock>())
                .map(|arg| arg.format(self, ctx)),
        )
    }

    /// Converts parenthesized arguments as a comma-separated list.
    ///
    /// The fold style is refined by [`suggest_fold_style_for_args`]; empty argument
    /// lists always fold.
    pub(super) fn parenthesized_args_normal(
        &'a self,
        ctx: Context,
        args: Args<'a>,
        paren_nodes: &'a [SyntaxNode],
    ) -> ArenaDoc<'a> {
        let ctx = ctx.with_mode(Mode::CodeCont);

        let pargs = paren_nodes
            .iter()
            .filter_map(SyntaxNode::cast)
            .collect_vec();

        let fold_style = match self.fold_style(ctx, args.to_untyped()) {
            _ if pargs.is_empty() => FoldStyle::Always,
            FoldStyle::Always => FoldStyle::Always,
            _ if ctx.break_suppressed && pargs.len() == 1 => FoldStyle::Always,
            _ if ctx.break_suppressed => suggest_fold_style_for_args(&pargs, FoldStyle::Fit),
            fold_style => suggest_fold_style_for_args(&pargs, fold_style),
        };

        ListStylist::new(self)
            .keep_linebreak(self.config.blank_lines_upper_bound)
            .with_fold_style(fold_style)
            // We should ignore additional args here.
            .process_slice::<Arg>(ctx, paren_nodes)
            .print_doc(ListStyle {
                ..Default::default()
            })
    }

    /// Converts parenthesized arguments as a plain, indented list via [`PlainStylist`].
    fn parenthesized_args_as_list(
        &'a self,
        ctx: Context,
        paren_nodes: &'a [SyntaxNode],
    ) -> ArenaDoc<'a> {
        let ctx = ctx.with_mode(Mode::CodeCont);

        let inner = PlainStylist::new(self)
            .process_slice::<Arg>(ctx, paren_nodes)
            .print_doc();
        self.indent(inner).parens()
    }

    /// Args in math do not have trailing content args.
    fn args_in_math(&'a self, ctx: Context, args: Args<'a>) -> ArenaDoc<'a> {
        self.math_args(ctx, args.to_untyped())
    }

    /// Converts the children of a math argument list.
    ///
    /// Semicolons and `#`-prefixed code receive special spacing; the list is
    /// block-indented when the source spans multiple lines.
    fn math_args(&'a self, ctx: Context, args: &'a SyntaxNode) -> ArenaDoc<'a> {
        // strip spaces
        let mut peek_linebreak = false;
        let children = {
            let children = args.children().as_slice();
            let i = children.iter().position(|child| {
                if child.kind() == SyntaxKind::Space {
                    peek_linebreak = child.leaf_text().has_linebreak();
                }
                !matches!(child.kind(), SyntaxKind::LeftParen | SyntaxKind::Space)
            });
            let j = children.iter().rposition(|child| {
                !matches!(child.kind(), SyntaxKind::RightParen | SyntaxKind::Space)
            });
            match (i, j) {
                (Some(i), Some(j)) if i <= j => &children[i..=j],
                _ => &children[0..0],
            }
        };

        let mut peek_arg = false;
        let mut peek_hashed_arg = false;
        let inner = self.flow_slice(ctx, children, |ctx, child| {
            let at_arg = std::mem::take(&mut peek_arg);
            let at_hashed_arg = std::mem::take(&mut peek_hashed_arg);
            let at_linebreak = std::mem::take(&mut peek_linebreak);
            match child.kind() {
                SyntaxKind::Comma => FlowItem::tight_spaced(self.arena.text(",")),
                SyntaxKind::Semicolon => FlowItem::new(self.arena.text(";"), at_hashed_arg, true),
                SyntaxKind::Space => {
                    peek_hashed_arg = at_hashed_arg || at_arg;
                    if child.leaf_text().has_linebreak() {
                        peek_linebreak = true;
                        FlowItem::tight(self.arena.hard_line())
                    } else {
                        FlowItem::none()
                    }
                }
                _ => {
                    if let Some(arg) = child.cast::<Arg>() {
                        peek_arg = !arg.to_untyped().leaf_text().is_empty();
                        peek_hashed_arg = ctx.mode.is_code()
                            || is_ends_with_hashed_expr(arg.to_untyped().children());
                        let ctx = ctx.aligned(
                            if at_linebreak || arg.to_untyped().kind() == SyntaxKind::MathDelimited
                            {
                                AlignMode::Inner
                            } else {
                                AlignMode::Never
                            },
                        );
                        FlowItem::spaced(arg.format(self, ctx))
                    } else {
                        FlowItem::none()
                    }
                }
            }
        });
        if self.attr_store.is_multiline(args) {
            self.block_indent(inner).group().parens()
        } else {
            inner.parens()
        }
    }
}

/// Returns whether the children end with a `#expr` sequence.
fn is_ends_with_hashed_expr(children: std::slice::Iter<'_, SyntaxNode>) -> bool {
    matches!(children.as_slice(), [.., hash, expr] if hash.kind() == SyntaxKind::Hash && expr.is::<Expr>())
}

/// Suggests a folding style (`FoldStyle`) for parenthesized function-call arguments
/// based on their structure and content.
///
/// Rules (ordered):
/// 1. **Empty argument list:**
///    - -> `FoldStyle::Always`
/// 2. **Single combinable argument:**
///    - The only argument is a function call -> `FoldStyle::Compact`
///    - Otherwise -> `FoldStyle::Always`
/// 3. **Multiple arguments without multiline flavor, combinable last argument:**
///    - The last argument is "combinable" (e.g., nested call, array, dictionary, or parenthesized group),
///      and all preceding arguments are simple (not blocks),
///      and the last argument must not be an array (or dictionary) if any previous argument is also an array (or dictionary)
///      -> `FoldStyle::Compact`
/// 4. **Otherwise:**
///    - -> the original fold style
///
/// # Parameters
/// - `pargs`: A slice of parenthesized arguments to analyze.
/// - `hint`: The fallback fold style to use if no rule matches.
///
/// # Returns
/// - The suggested `FoldStyle`
fn suggest_fold_style_for_args(pargs: &[Arg], hint: FoldStyle) -> FoldStyle {
    let Some((&last, initials)) = pargs.split_last() else {
        return FoldStyle::Always; // This should have been covered by call site.
    };
    let last_expr = args::unwrap_expr_deep(last);

    if !args::is_combinable(last_expr) {
        return hint;
    }

    // If there’s only one argument and it’s a code block, always fold.
    // Otherwise, respect its flavor.
    if initials.is_empty() {
        return if matches!(last_expr, Expr::CodeBlock(_)) {
            FoldStyle::Always
        } else if hint == FoldStyle::Never {
            FoldStyle::Never
        } else {
            FoldStyle::Compact
        };
    }
    if hint == FoldStyle::Never {
        return hint;
    }

    let last_expr_kind = last_expr.to_untyped().kind();
    if initials.iter().any(|&arg| {
        // returns true if bad
        let expr = args::unwrap_expr_deep(arg);
        match expr {
            expr if args::is_blocky(expr) => true,
            _ if expr.to_untyped().kind() != last_expr_kind => false,
            Expr::Array(array) if array.items().next().is_some() => true,
            Expr::Dict(dict) if dict.items().next().is_some() => true,
            _ => false,
        }
    }) {
        return hint;
    }

    FoldStyle::Compact
}
