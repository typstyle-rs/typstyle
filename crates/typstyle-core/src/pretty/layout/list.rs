//! Lays out delimited lists of items, such as function arguments or dict entries.
//!
//! Items and inter-item trivia (comments, line breaks) are collected, then printed
//! according to a [`FoldStyle`] and a [`ListStyle`].

use typst_syntax::{SyntaxKind, SyntaxNode};

use crate::{
    ext::StrExt,
    kind::SyntaxKindExt,
    pretty::{
        Context, Format, Mode, PrettyPrinter,
        layout::{ItemFn, format_item},
        prelude::*,
        style::FoldStyle,
    },
};

/// A sequence of syntax nodes stored either contiguously or as references.
enum NodeList<'a, 'b> {
    Slice(&'a [SyntaxNode]),
    Refs(&'b [&'a SyntaxNode]),
}

/// Per-item converter callback: a stateless function pointer or a stateful closure.
enum ItemChecker<'a, 'b> {
    Fn(ItemFn<'a>),
    Dyn(&'b mut dyn FnMut(Context, &'a SyntaxNode) -> Option<ArenaDoc<'a>>),
}

impl<'a> ItemChecker<'a, '_> {
    #[inline]
    fn check(
        &mut self,
        printer: &'a PrettyPrinter<'a>,
        ctx: Context,
        node: &'a SyntaxNode,
    ) -> Option<ArenaDoc<'a>> {
        match self {
            Self::Fn(f) => f(printer, ctx, node),
            Self::Dyn(f) => f(ctx, node),
        }
    }
}

/// Lays out a delimited list of items, collecting the trivia between them.
pub struct ListStylist<'a> {
    /// The printer that provides the arena and comment conversion.
    printer: &'a PrettyPrinter<'a>,

    /// Whether pending comments can be attached after the last item.
    can_attach: bool,
    /// Comments that are not yet attached to any item.
    free_comments: Vec<ArenaDoc<'a>>,
    /// Whether a `#` token was seen, so the next item is converted in code mode and
    /// prefixed with `#`.
    peek_hash: bool,
    /// The collected items, comments, and line breaks in source order.
    items: Vec<Item<'a>>,
    /// The number of real items, excluding comments and line breaks.
    real_item_count: usize,
    /// Whether any comment was collected.
    has_comment: bool,
    /// Whether any line comment was collected, which forbids folding.
    has_line_comment: bool,

    /// The fold style to print the list with.
    fold_style: FoldStyle,
    /// Whether to disallow attaching pending comments to the front of the next item.
    disallow_front_comment: bool,
    /// Whether comments must stay attached to items instead of being put on their
    /// own lines.
    disallow_comment_detach: bool,
    /// Some: max_consecutive_lines; None: ignore
    keep_linebreak: Option<usize>,
}

/// An element of the list: a real item, a detached comment, or a line break.
enum Item<'a> {
    /// Detached comments that can be put on a line.
    Comment(ArenaDoc<'a>),
    /// List item with attached comments.
    Commented {
        /// The list item.
        body: ArenaDoc<'a>,
        /// Attached comments. Leading space included.
        after: Option<ArenaDoc<'a>>,
    },
    /// Linebreaks
    Linebreak(usize),
}

/// Delimiters, separators, and special cases used to print a laid-out list.
pub struct ListStyle {
    /// The separator between items.
    pub separator: &'static str,
    /// The delimiter of the list.
    pub delim: (&'static str, &'static str),
    /// Whether can add linebreaks inside the delimiters.
    pub tight_delim: bool,
    /// Whether to add an addition space inside the delimiters if the list is flat.
    pub add_delim_space: bool,
    /// Whether a trailing separator is need if the list contains only one item.
    pub add_trailing_sep_single: bool,
    /// Whether a trailing separator is always needed.
    pub add_trailing_sep_always: bool,
    /// Whether can omit the delimiter if the list contains only one item.
    pub omit_delim_single: bool,
    /// Whether can omit the delimiter if the list is flat.
    pub omit_delim_flat: bool,
    /// Whether can omit the delimiter if the list is empty.
    pub omit_delim_empty: bool,
    /// Whether not to indent the items.
    pub no_indent: bool,
    /// Whether use soft linebreaks to wrap items.
    pub soft_break: bool,
    /// Whether the boundary breaks form their own group. When `false`, an enclosing
    /// group decides whether they break, while the items keep their own groups.
    pub group_boundary: bool,
}

impl Default for ListStyle {
    fn default() -> Self {
        Self {
            separator: ",",
            delim: ("(", ")"),
            tight_delim: false,
            add_delim_space: false,
            add_trailing_sep_single: false,
            add_trailing_sep_always: false,
            omit_delim_single: false,
            omit_delim_flat: false,
            omit_delim_empty: false,
            no_indent: false,
            soft_break: false,
            group_boundary: true,
        }
    }
}

impl<'a> ListStylist<'a> {
    /// Creates a new stylist with default settings.
    pub fn new(printer: &'a PrettyPrinter<'a>) -> Self {
        Self {
            printer,

            can_attach: false,
            free_comments: Default::default(),
            peek_hash: false,
            items: Default::default(),
            real_item_count: 0,
            has_comment: false,
            has_line_comment: false,

            fold_style: FoldStyle::Fit,
            disallow_front_comment: false,
            disallow_comment_detach: false,
            keep_linebreak: None,
        }
    }

    /// Preserves up to `count` blank lines between items, collapsing any excess.
    pub fn keep_linebreak(mut self, count: usize) -> Self {
        self.keep_linebreak = Some(count);
        self
    }

    /// Disallows attaching pending comments to the front of the next item; they are
    /// emitted on their own lines instead.
    pub fn disallow_front_comment(mut self) -> Self {
        self.disallow_front_comment = true;
        self
    }

    /// Sets the fold style of the list.
    ///
    /// With [`FoldStyle::Always`], comments cannot be detached onto their own lines.
    pub fn with_fold_style(mut self, fold_style: FoldStyle) -> Self {
        self.fold_style = fold_style;
        if fold_style == FoldStyle::Always {
            self.disallow_comment_detach = true;
        }
        self
    }

    /// Force to fold if `cond` is true. Has no effect the list contains any comment.
    pub fn always_fold_if(mut self, cond: bool) -> Self {
        if !self.has_comment && cond {
            self.fold_style = FoldStyle::Always;
        }
        self
    }
}

impl<'a> ListStylist<'a> {
    /// Processes the children of a list node as `T` items.
    #[inline]
    pub fn process_list<T: Format<'a>>(self, ctx: Context, list_node: &'a SyntaxNode) -> Self {
        self.process(
            ctx,
            NodeList::Slice(list_node.children().as_slice()),
            ItemChecker::Fn(format_item::<T>),
        )
    }

    /// Processes a slice of nodes, converting those that can be cast to `T`.
    #[inline]
    pub fn process_slice<T: Format<'a>>(self, ctx: Context, nodes: &'a [SyntaxNode]) -> Self {
        self.process(
            ctx,
            NodeList::Slice(nodes),
            ItemChecker::Fn(format_item::<T>),
        )
    }

    /// Processes a slice of node references, converting those that can be cast to `T`.
    #[inline]
    pub fn process_nodes<T: Format<'a>>(self, ctx: Context, nodes: &[&'a SyntaxNode]) -> Self {
        self.process(
            ctx,
            NodeList::Refs(nodes),
            ItemChecker::Fn(format_item::<T>),
        )
    }

    /// Processes the children of a node with a custom item checker.
    #[inline]
    pub fn process_list_with(
        self,
        ctx: Context,
        list_node: &'a SyntaxNode,
        item_checker: &mut dyn FnMut(Context, &'a SyntaxNode) -> Option<ArenaDoc<'a>>,
    ) -> Self {
        self.process(
            ctx,
            NodeList::Slice(list_node.children().as_slice()),
            ItemChecker::Dyn(item_checker),
        )
    }

    /// Processes a slice of node references with a custom item checker.
    #[inline]
    pub fn process_nodes_with(
        self,
        ctx: Context,
        nodes: &[&'a SyntaxNode],
        item_checker: &mut dyn FnMut(Context, &'a SyntaxNode) -> Option<ArenaDoc<'a>>,
    ) -> Self {
        self.process(ctx, NodeList::Refs(nodes), ItemChecker::Dyn(item_checker))
    }

    #[inline(never)]
    fn process(
        mut self,
        ctx: Context,
        nodes: NodeList<'a, '_>,
        mut item_checker: ItemChecker<'a, '_>,
    ) -> Self {
        match nodes {
            NodeList::Slice(nodes) => {
                for node in nodes {
                    let item_ctx = ctx.with_mode_if(Mode::Code, self.peek_hash);
                    let item = item_checker.check(self.printer, item_ctx, node);
                    self.step(node, item);
                }
            }
            NodeList::Refs(nodes) => {
                for &node in nodes {
                    let item_ctx = ctx.with_mode_if(Mode::Code, self.peek_hash);
                    let item = item_checker.check(self.printer, item_ctx, node);
                    self.step(node, item);
                }
            }
        }
        self.process_windup();
        self
    }

    /// Adds a real item or processes the node as trivia.
    fn step(&mut self, node: &'a SyntaxNode, item_body: Option<ArenaDoc<'a>>) {
        if let Some(item_body) = item_body {
            self.add_item(item_body);
            self.peek_hash = false;
        } else {
            self.peek_hash = false;
            self.process_trivia(node);
        }
    }

    /// Adds a real item, flushing any pending comments in front of it.
    fn add_item(&mut self, item_body: ArenaDoc<'a>) {
        let arena = &self.printer.arena;

        self.real_item_count += 1;
        let before = if self.disallow_front_comment {
            self.detach_comments();
            arena.nil()
        } else if self.free_comments.is_empty() {
            arena.nil()
        } else {
            // TODO - this may work with FoldStyle::Always
            let sep = if self.disallow_comment_detach {
                arena.space()
            } else {
                arena.line()
            };
            let doc = arena.intersperse(self.free_comments.drain(..), sep.clone()) + sep;
            if self.disallow_comment_detach {
                doc
            } else {
                doc.group()
            }
        };
        let hash = if self.peek_hash {
            arena.text("#")
        } else {
            arena.nil()
        };
        self.items.push(Item::Commented {
            body: (before + hash + item_body),
            after: None,
        });
        self.can_attach = true;
    }

    /// Processes a non-item node: collects comments, attaches them on commas,
    /// records line breaks (honoring [`Self::keep_linebreak`]), and peeks `#` tokens.
    fn process_trivia(&mut self, node: &'a SyntaxNode) {
        match node.kind() {
            kind if kind.is_comment() => {
                self.has_comment = true;
                // Line comment cannot appear in single line block
                if kind == SyntaxKind::LineComment {
                    self.has_line_comment = true;
                    self.fold_style = FoldStyle::Never;
                }
                self.free_comments.push(self.printer.comment(node));
            }
            SyntaxKind::Comma => {
                self.try_attach_comments();
            }
            SyntaxKind::Space => {
                let newline_cnt = node.leaf_text().count_linebreaks();
                if newline_cnt > 0 {
                    self.attach_or_detach_comments();
                    self.can_attach = false;
                    if let Some(nl) = self.keep_linebreak
                        && newline_cnt >= 2
                        && !self.items.is_empty()
                    {
                        self.items.push(Item::Linebreak((newline_cnt - 1).min(nl)));
                    }
                }
            }
            SyntaxKind::Hash => {
                self.peek_hash = true;
            }
            _ => {}
        }
    }

    /// Process remaining free comments and trailing lines.
    fn process_windup(&mut self) {
        self.attach_or_detach_comments();
        while let Some(Item::Linebreak(_)) = self.items.last() {
            self.items.pop();
        }
    }

    /// Try attaching free comments. If it fails, detach them.
    fn attach_or_detach_comments(&mut self) {
        if !self.try_attach_comments() {
            self.detach_comments();
        }
    }

    /// Attack free comments to the last item if possible.
    fn try_attach_comments(&mut self) -> bool {
        if self.can_attach && !self.free_comments.is_empty() {
            let arena = &self.printer.arena;
            if let Some(Item::Commented { after, .. }) = self.items.last_mut() {
                let added =
                    arena.space() + arena.intersperse(self.free_comments.drain(..), space());
                match after {
                    Some(cmt) => *cmt += added,
                    Option::None => *after = Some(added),
                }
                return true;
            }
        }
        false
    }

    /// Make all free comments detached.
    fn detach_comments(&mut self) {
        self.items
            .extend(self.free_comments.drain(..).map(Item::Comment));
    }
}

impl<'a> ListStylist<'a> {
    /// Create Doc from items in self.
    ///
    /// For attached comments:
    /// - break: `xxx, /* yyy */`, `xxx,`
    /// - flat: `xxx /* yyy */, `, `xxx, `
    pub fn print_doc(self, sty: ListStyle) -> ArenaDoc<'a> {
        let arena = &self.printer.arena;

        let delim = sty.delim;
        if self.items.is_empty() {
            return if sty.omit_delim_empty {
                arena.nil()
            } else {
                arena.text(delim.0) + delim.1
            };
        }

        let is_single = self.real_item_count == 1;
        let sep = arena.text(sty.separator);
        let fold_style = if self.has_line_comment {
            FoldStyle::Never
        } else {
            self.fold_style
        };
        let item_count = self.items.len();

        let group_boundary = |doc: ArenaDoc<'a>| {
            if sty.group_boundary { doc.group() } else { doc }
        };
        let enclose_fitted = |inner: ArenaDoc<'a>| {
            if is_single && sty.omit_delim_single {
                group_boundary(inner)
            } else if sty.omit_delim_flat {
                group_boundary(inner.enclose(
                    arena.text(delim.0).when_group_break(),
                    arena.text(delim.1).when_group_break(),
                ))
            } else if sty.add_delim_space {
                group_boundary(inner.enclose(
                    arena.text(delim.0) + arena.space().when_group_flat(),
                    arena.space().when_group_flat() + arena.text(delim.1),
                ))
            } else {
                group_boundary(inner).enclose(delim.0, delim.1)
            }
        };

        let mut seen_real_items = 0;
        match fold_style {
            FoldStyle::Never => {
                let mut inner = if sty.tight_delim {
                    arena.nil()
                } else {
                    arena.hard_line()
                };
                for (i, item) in self.items.into_iter().enumerate() {
                    let is_last = i + 1 == item_count;
                    match item {
                        Item::Comment(cmt) => inner += cmt + hard_line(),
                        Item::Commented { body, after } => {
                            inner += body + sep.clone() + after;
                            if !sty.tight_delim || !is_last {
                                inner += hard_line();
                            }
                        }
                        Item::Linebreak(n) => inner += arena.hard_line().repeat(n),
                    }
                }
                if !sty.no_indent {
                    inner = self.printer.indent(inner);
                }
                inner.enclose(delim.0, delim.1)
            }
            FoldStyle::Always => {
                // TODO - this may implies `tight_delim`
                let mut inner = arena.nil();
                for (i, item) in self.items.into_iter().enumerate() {
                    let is_last = i + 1 == item_count;
                    match item {
                        Item::Comment(cmt) => {
                            inner += if is_last && sty.tight_delim {
                                cmt
                            } else {
                                cmt + space()
                            }
                        }
                        Item::Commented { body, after } => {
                            seen_real_items += 1;
                            let is_last_real = seen_real_items == self.real_item_count;
                            inner += body + after;
                            if !is_last_real {
                                inner += sep.clone() + space();
                            } else if sty.add_trailing_sep_always
                                || is_single && sty.add_trailing_sep_single
                            {
                                // trailing comma for one-size array
                                inner += sep.clone();
                            }
                        }
                        Item::Linebreak(_) => (),
                    }
                }
                inner = inner.group();
                if is_single && sty.omit_delim_single || sty.omit_delim_flat {
                    inner
                } else if sty.add_delim_space {
                    inner
                        .enclose(arena.space(), arena.space())
                        .enclose(delim.0, delim.1)
                } else {
                    inner.enclose(delim.0, delim.1)
                }
            }
            FoldStyle::Compact
                if !self.has_comment
                    && !self.items.iter().any(|it| matches!(it, Item::Linebreak(_))) =>
            {
                // no line comment or linebreak here
                let mut docs = vec![];
                for item in self.items {
                    match item {
                        Item::Comment(_) => {}
                        Item::Commented { body, .. } => {
                            docs.push(body);
                        }
                        Item::Linebreak(_) => {}
                    }
                }
                let last = docs.pop().unwrap();
                let inner = if docs.is_empty() {
                    // only one item
                    let compact = if sty.add_trailing_sep_single {
                        last.clone() + sep.clone()
                    } else {
                        last.clone()
                    };
                    let expanded = self.printer.block_indent(last + sep.clone());

                    compact.partial_union(expanded)
                } else {
                    let compact = arena.concat(
                        docs.iter()
                            .map(|doc| doc.clone().flatten() + sep.clone() + space()),
                    ) + last.clone();

                    let expanded = self.printer.block_indent(
                        arena.concat(
                            docs.iter()
                                .map(|doc| doc.clone() + sep.clone() + arena.line()),
                        ) + last
                            + sep.clone(),
                    );

                    compact.partial_union(expanded)
                };
                enclose_fitted(inner)
            }
            FoldStyle::Fit | FoldStyle::Compact => {
                let ln = if sty.soft_break && !self.has_line_comment {
                    arena.softline()
                } else {
                    arena.line()
                }
                .into_ref();
                let ln_last = arena.line_();

                let mut inner = if sty.tight_delim {
                    arena.nil()
                } else {
                    arena.line_()
                };
                for (i, item) in self.items.into_iter().enumerate() {
                    let is_last = i + 1 == item_count;
                    match item {
                        Item::Comment(cmt) => {
                            inner += if is_last && sty.tight_delim {
                                cmt
                            } else {
                                cmt + hard_line()
                            }
                        }
                        Item::Commented { body, after } => {
                            seen_real_items += 1;
                            let is_last_real = seen_real_items == self.real_item_count;
                            let follow = if let Some(after) = after {
                                let follow_break = sep.clone() + after.clone();
                                let follow_flat = if !is_last_real
                                    || sty.add_trailing_sep_always
                                    || is_single && sty.add_trailing_sep_single
                                {
                                    after + sep.clone()
                                } else {
                                    after
                                };
                                follow_break.flat_alt(follow_flat)
                            } else {
                                #[allow(clippy::let_and_return)]
                                let follow = if is_last_real && sty.tight_delim {
                                    arena.nil()
                                } else if !is_last_real
                                    || sty.add_trailing_sep_always
                                    || is_single && sty.add_trailing_sep_single
                                {
                                    sep.clone()
                                } else {
                                    sep.clone().when_group_break()
                                };
                                follow
                            };
                            let ln = if !is_last_real {
                                ln.clone()
                            } else if sty.tight_delim {
                                arena.nil()
                            } else {
                                ln_last.clone()
                            };
                            inner += body + follow + ln;
                        }
                        Item::Linebreak(n) => inner += arena.line_().repeat(n),
                    }
                }
                if !sty.no_indent {
                    inner = self.printer.indent(inner);
                }
                enclose_fitted(inner)
            }
        }
    }
}
