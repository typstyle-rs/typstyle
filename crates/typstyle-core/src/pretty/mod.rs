//! The core pretty-printing machinery: converts a Typst syntax tree into a
//! [`prettyless`] document.
//!
//! Conversions live in per-construct modules (`markup`, `math`, `code_*`, ...) and are
//! driven by the generic layout engines in the `layout` module. The [`context`] module
//! carries the per-traversal state, and [`style`] holds source-flavored style decisions.

pub mod context;
pub mod prelude;
pub mod style;

mod args;
mod code_chain;
mod code_flow;
mod code_list;
mod code_misc;
mod comment;
mod func_call;
mod import;
mod layout;
mod markup;
mod math;
mod math_align;
mod parened_expr;
mod table;
mod text;
mod util;

pub use context::{Context, Mode};
pub(crate) use markup::MarkupScope;
use prelude::*;
use prettyless::{IndentationPolicy, RenderOptions};
use style::{FoldStyle, is_multiline_flavored};
use typst_syntax::{SyntaxNode, ast::*};

use crate::{AttrStore, Config, Error};

/// Converts a typed Typst AST node into a pretty-print document.
pub(super) trait Format<'a>: AstNode<'a> + Copy {
    /// Formats this node assuming any `@typstyle off` check has already run.
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a>;

    /// Formats this node, returning verbatim source if `@typstyle off` applies.
    ///
    /// By default this delegates directly to [`Self::format_unchecked`]. Entry and
    /// container-item AST types that can be targeted directly by `@typstyle off`
    /// override this via [`PrettyPrinter::format_checked`].
    #[inline]
    fn format(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        self.format_unchecked(p, ctx)
    }
}

/// The core pretty printer that converts a Typst syntax tree into a pretty document.
///
/// It holds the style [`Config`], the [`AttrStore`] for format-disabled regions, and the
/// document [`Arena`] that all produced documents are allocated in.
pub struct PrettyPrinter<'a> {
    config: Config,
    attr_store: AttrStore,
    arena: Arena<'a>,
}

impl<'a> PrettyPrinter<'a> {
    /// Creates a new printer with the given style configuration and node attributes.
    ///
    /// This low-level constructor has no source to inspect. Resolve source-dependent
    /// policies with [`Config::for_source`] first; unresolved preservation uses LF.
    pub fn new(config: Config, attr_store: AttrStore) -> Self {
        Self {
            config,
            attr_store,
            arena: Arena::new(),
        }
    }

    /// Returns the style configuration of this printer.
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Builds the render options for rendering documents produced by this printer.
    ///
    /// Lines are wrapped at [`Config::max_width`] columns, and indentation is written
    /// lazily (deferred) so that blank lines and trailing breaks carry no trailing spaces.
    pub(crate) fn render_options(&self) -> RenderOptions {
        RenderOptions::new(self.config.max_width)
            .with_line_ending(match self.config.line_ending {
                crate::LineEnding::Lf | crate::LineEnding::Preserve => prettyless::LineEnding::Lf,
                crate::LineEnding::Crlf => prettyless::LineEnding::Crlf,
            })
            .with_indentation_policy(IndentationPolicy::Deferred)
    }

    /// Determines how the items of a list-like node should be laid out.
    ///
    /// A node with a line break before its first item ([`is_multiline_flavored`]) keeps
    /// one item per line ([`FoldStyle::Never`]); otherwise, items are folded if they fit
    /// on one line ([`FoldStyle::Fit`]). When line breaks are suppressed in the
    /// [`Context`], folding is preferred: multiline nodes fall back to
    /// [`FoldStyle::Fit`], and others are always folded ([`FoldStyle::Always`]).
    pub(super) fn fold_style(&self, ctx: Context, node: &'a SyntaxNode) -> FoldStyle {
        let is_multiline = is_multiline_flavored(node);
        if ctx.break_suppressed {
            return if is_multiline {
                FoldStyle::Fit
            } else {
                FoldStyle::Always
            };
        }
        if is_multiline {
            FoldStyle::Never
        } else {
            FoldStyle::Fit
        }
    }
}

/// Utilities
impl<'a> PrettyPrinter<'a> {
    /// Nests the document by one indentation level ([`Config::tab_spaces`] spaces).
    pub(crate) fn indent(&'a self, doc: ArenaDoc<'a>) -> ArenaDoc<'a> {
        doc.nest(self.config.tab_spaces as isize)
    }

    /// Wraps a document into an indented block delimited by line breaks.
    ///
    /// The leading break and the document are nested together, so the block body sits
    /// one indentation level deeper than the surrounding text.
    pub(crate) fn block_indent(&'a self, doc: ArenaDoc<'a>) -> ArenaDoc<'a> {
        self.indent(self.arena.line_() + doc) + self.arena.line_()
    }
}

impl<'a> PrettyPrinter<'a> {
    /// Formats `node`, returning verbatim source if `@typstyle off` applies.
    #[inline]
    pub(super) fn format_checked<T: Format<'a>>(&'a self, ctx: Context, node: T) -> ArenaDoc<'a> {
        if let Some(doc) = self.check_disabled(node.to_untyped()) {
            return doc;
        }
        node.format_unchecked(self, ctx)
    }

    /// Returns a verbatim conversion of the node if formatting is disabled for it
    /// (e.g., by a `@typstyle off` comment), or [`None`] otherwise.
    #[inline]
    pub(super) fn check_disabled(&'a self, node: &'a SyntaxNode) -> Option<ArenaDoc<'a>> {
        if self.attr_store.has_disabled() {
            self.check_disabled_slow(node)
        } else {
            None
        }
    }

    /// Slow path for [`Self::check_disabled`], kept out-of-line so call sites only pay
    /// for the `has_disabled` branch in `.text`.
    #[cold]
    #[inline(never)]
    fn check_disabled_slow(&'a self, node: &'a SyntaxNode) -> Option<ArenaDoc<'a>> {
        if self.attr_store.is_format_disabled(node) {
            Some(self.verbatim(node))
        } else {
            None
        }
    }

    /// Converts a node by reproducing its full source text, including all of its
    /// descendants, as is.
    ///
    /// For inner or lead nodes only.
    pub(super) fn verbatim(&'a self, node: &'a SyntaxNode) -> ArenaDoc<'a> {
        let text = node.full_text();
        self.arena.multiline_text(text.to_string())
    }

    /// Produce a document that reproduces the given text as is, including all line
    /// breaks.
    pub(crate) fn verbatim_text(&'a self, text: &'a str) -> ArenaDoc<'a> {
        self.arena.multiline_text(text)
    }

    /// Emits the leaf text of a node as is.
    ///
    /// For leaf nodes only.
    pub(super) fn trivia(&'a self, node: &'a SyntaxNode) -> ArenaDoc<'a> {
        self.arena.text(node.leaf_text().as_str())
    }

    /// Converts a root syntax node into a document, starting from the given [`Mode`].
    ///
    /// The node is dispatched by its kind: it must be a [`Markup`], [`Code`], [`Expr`],
    /// or [`Pattern`]. Returns [`Error::SyntaxError`] if it is none of these.
    pub fn try_convert_with_mode(
        &'a self,
        node: &'a SyntaxNode,
        mode: Mode,
    ) -> Result<ArenaDoc<'a>, Error> {
        self.try_convert_with_scope(node, mode, MarkupScope::Document)
    }

    /// Like [`Self::try_convert_with_mode`], but with an explicit [`MarkupScope`] for
    /// the top-level markup.
    ///
    /// Partial formatting uses [`MarkupScope::Fragment`] to format a selection within
    /// markup while retaining its own whitespace boundaries.
    pub(crate) fn try_convert_with_scope(
        &'a self,
        node: &'a SyntaxNode,
        mode: Mode,
        markup_scope: MarkupScope,
    ) -> Result<ArenaDoc<'a>, Error> {
        let ctx = Context::default().with_mode(mode);
        let doc = if let Some(markup) = node.cast::<Markup>() {
            self.markup_with_scope(ctx, markup, markup_scope)
        } else if let Some(code) = node.cast::<Code>() {
            code.format(self, ctx)
        } else if let Some(expr) = node.cast::<Expr>() {
            expr.format(self, ctx)
        } else if let Some(pattern) = node.cast::<Pattern>() {
            pattern.format(self, ctx)
        } else {
            return Err(Error::SyntaxError);
        };
        Ok(doc)
    }

    /// Converts an expression, checking first whether its formatting is disabled.
    ///
    /// Disabled expressions (e.g., marked by `@typstyle off`) are converted verbatim;
    /// otherwise they are dispatched by kind.
    pub fn convert_expr(&'a self, ctx: Context, expr: Expr<'a>) -> ArenaDoc<'a> {
        expr.format(self, ctx)
    }

    /// Emits a fixed keyword, such as `none` or `break`, as plain text.
    pub(super) fn literal(&'a self, literal: &'a str) -> ArenaDoc<'a> {
        self.arena.text(literal)
    }
}

impl<'a> Format<'a> for Expr<'a> {
    fn format(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.format_checked(ctx, self)
    }

    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        match self {
            Expr::Text(t) => t.format_unchecked(p, ctx),
            Expr::Space(s) => s.format_unchecked(p, ctx),
            Expr::Linebreak(b) => p.trivia(b.to_untyped()),
            Expr::Parbreak(b) => b.format_unchecked(p, ctx),
            Expr::Escape(e) => p.trivia(e.to_untyped()),
            Expr::Shorthand(s) => p.trivia(s.to_untyped()),
            Expr::SmartQuote(s) => p.trivia(s.to_untyped()),
            Expr::Strong(s) => s.format_unchecked(p, ctx),
            Expr::Emph(e) => e.format_unchecked(p, ctx),
            Expr::Raw(r) => r.format_unchecked(p, ctx),
            Expr::Link(l) => p.trivia(l.to_untyped()),
            Expr::Label(l) => p.trivia(l.to_untyped()),
            Expr::Ref(r) => r.format_unchecked(p, ctx),
            Expr::Heading(h) => h.format_unchecked(p, ctx),
            Expr::ListItem(l) => l.format_unchecked(p, ctx),
            Expr::EnumItem(e) => e.format_unchecked(p, ctx),
            Expr::TermItem(t) => t.format_unchecked(p, ctx),
            Expr::Equation(e) => e.format_unchecked(p, ctx),
            Expr::Math(m) => m.format_unchecked(p, ctx),
            Expr::MathText(math_text) => p.trivia(math_text.to_untyped()),
            Expr::MathIdent(mi) => p.trivia(mi.to_untyped()),
            Expr::MathFieldAccess(mfa) => p.verbatim(mfa.to_untyped()),
            Expr::MathAlignPoint(map) => p.trivia(map.to_untyped()),
            Expr::MathCall(mc) => mc.format_unchecked(p, ctx),
            Expr::MathDelimited(md) => md.format_unchecked(p, ctx),
            Expr::MathAttach(ma) => ma.format_unchecked(p, ctx),
            Expr::MathPrimes(mp) => mp.format_unchecked(p, ctx),
            Expr::MathFrac(mf) => mf.format_unchecked(p, ctx),
            Expr::MathRoot(mr) => mr.format_unchecked(p, ctx),
            Expr::MathShorthand(ms) => p.trivia(ms.to_untyped()),
            Expr::Ident(i) => i.format_unchecked(p, ctx),
            Expr::None(_) => p.literal("none"),
            Expr::Auto(_) => p.literal("auto"),
            Expr::Bool(b) => p.trivia(b.to_untyped()),
            Expr::Int(i) => p.trivia(i.to_untyped()),
            Expr::Float(f) => p.trivia(f.to_untyped()),
            Expr::Numeric(n) => p.trivia(n.to_untyped()),
            Expr::Str(s) => p.trivia(s.to_untyped()),
            Expr::CodeBlock(c) => c.format_unchecked(p, ctx),
            Expr::ContentBlock(c) => c.format_unchecked(p, ctx),
            Expr::Parenthesized(paren) => paren.format_unchecked(p, ctx),
            Expr::Array(a) => a.format_unchecked(p, ctx),
            Expr::Dict(d) => d.format_unchecked(p, ctx),
            Expr::Unary(u) => u.format_unchecked(p, ctx),
            Expr::Binary(b) => b.format_unchecked(p, ctx),
            Expr::FieldAccess(fa) => fa.format_unchecked(p, ctx),
            Expr::FuncCall(fc) => fc.format_unchecked(p, ctx),
            Expr::Closure(c) => c.format_unchecked(p, ctx),
            Expr::LetBinding(l) => l.format_unchecked(p, ctx),
            Expr::DestructAssignment(da) => da.format_unchecked(p, ctx),
            Expr::SetRule(s) => s.format_unchecked(p, ctx),
            Expr::ShowRule(s) => s.format_unchecked(p, ctx),
            Expr::Contextual(c) => p.expr_flow(ctx, c.to_untyped()),
            Expr::Conditional(c) => p.expr_flow(ctx, c.to_untyped()),
            Expr::WhileLoop(w) => p.expr_flow(ctx, w.to_untyped()),
            Expr::ForLoop(f) => f.format_unchecked(p, ctx),
            Expr::ModuleImport(i) => i.format_unchecked(p, ctx),
            Expr::ModuleInclude(i) => p.expr_flow(ctx, i.to_untyped()),
            Expr::LoopBreak(_) => p.literal("break"),
            Expr::LoopContinue(_) => p.literal("continue"),
            Expr::FuncReturn(r) => p.expr_flow(ctx, r.to_untyped()),
        }
    }
}
