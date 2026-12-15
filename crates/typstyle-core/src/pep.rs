//! A "pretty expressive printer" style backend (Pareto-frontier layout resolver).
//!
//! Replaces the greedy Wadler/Leijen printer (`prettyless`) with a resolver that keeps,
//! for every sub-document and starting column, the Pareto frontier of layouts, ordered by
//! `(overflow, lines)` cost and final column. No left-to-right greedy decisions are made:
//! the best layout is chosen globally.
//!
//! The document language mirrors the subset of `prettyless`'s API that typstyle uses.

use std::{borrow::Cow, cell::RefCell, collections::HashMap, fmt, rc::Rc};

use unicode_width::UnicodeWidthStr;

const OVERFLOW_LINE_PENALTY: u64 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cost {
    /// Sum over overflowing lines of `overflow columns` plus a constant penalty per line.
    pub overflow: u64,
    /// Number of line breaks.
    pub lines: u64,
}

impl Cost {
    const ZERO: Cost = Cost {
        overflow: 0,
        lines: 0,
    };
    fn add(self, o: Cost) -> Cost {
        Cost {
            overflow: self.overflow + o.overflow,
            lines: self.lines + o.lines,
        }
    }
}

impl Ord for Cost {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.overflow
            .cmp(&other.overflow)
            .then(self.lines.cmp(&other.lines))
    }
}
impl PartialOrd for Cost {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Break,
    Flat,
}

#[derive(Debug)]
enum NodeKind<'a> {
    Nil,
    Fail,
    Text(Cow<'a, str>),
    MultilineText(Cow<'a, str>),
    WeakSpace,
    WeakLine,
    HardLine,
    Append(u32, u32),
    LineSuffix(u32),
    Nest(isize, u32),
    DedentToRoot(u32),
    Align(u32),
    Flatten(u32),
    /// (break-side, flat-side)
    BreakOrFlat(u32, u32),
    Group(u32),
    Union(u32, u32),
    PartialUnion(u32, u32),
    ExpandParent,
}

pub struct Arena<'a> {
    nodes: RefCell<Vec<NodeKind<'a>>>,
}

/// A document handle. Cheap to copy; nodes live in the arena.
#[derive(Clone, Copy)]
pub struct Doc<'a> {
    arena: &'a Arena<'a>,
    id: u32,
}

pub trait IntoDoc<'a> {
    fn into_doc(self, arena: &'a Arena<'a>) -> Doc<'a>;
}

/// Allocator-free combinators mirroring `prettyless::combinators`.
pub mod combinators {
    use super::{Arena, Doc, IntoDoc};

    macro_rules! token {
        ($fn_name:ident, $ty:ident, $method:ident, $doc:expr) => {
            #[doc = $doc]
            pub const fn $fn_name() -> $ty {
                $ty
            }
            #[doc = concat!("Token returned by [`", stringify!($fn_name), "`].")]
            #[derive(Clone, Copy, Debug)]
            pub struct $ty;
            impl<'a> IntoDoc<'a> for $ty {
                fn into_doc(self, arena: &'a Arena<'a>) -> Doc<'a> {
                    arena.$method()
                }
            }
        };
    }

    token!(hard_line, HardLineToken, hard_line, "An unconditional line break.");
    token!(weak_line, WeakLineToken, weak_line, "A line break omitted on a fresh line.");
    token!(space, SpaceToken, space, "A single space.");
    token!(weak_space, WeakSpaceToken, weak_space, "A deferred space.");
    token!(soft_line_or_space, SoftLineOrSpaceToken, soft_line_or_space, "A soft line that becomes a space when flat.");
    token!(line_or_space, LineOrSpaceToken, line, "A line that becomes a space when flat.");
    token!(line_or_nil, LineOrNilToken, line_, "A line that becomes nothing when flat.");
}

impl<'a> IntoDoc<'a> for Doc<'a> {
    fn into_doc(self, _arena: &'a Arena<'a>) -> Doc<'a> {
        self
    }
}

impl<'a> IntoDoc<'a> for Option<Doc<'a>> {
    fn into_doc(self, arena: &'a Arena<'a>) -> Doc<'a> {
        match self {
            Some(d) => d,
            None => arena.nil(),
        }
    }
}

impl<'a> IntoDoc<'a> for &'a str {
    fn into_doc(self, arena: &'a Arena<'a>) -> Doc<'a> {
        arena.text(self)
    }
}

impl<'a> IntoDoc<'a> for String {
    fn into_doc(self, arena: &'a Arena<'a>) -> Doc<'a> {
        arena.text(self)
    }
}

impl<'a> IntoDoc<'a> for &'a String {
    fn into_doc(self, arena: &'a Arena<'a>) -> Doc<'a> {
        arena.text(self.as_str())
    }
}

impl<'a> Arena<'a> {
    pub fn new() -> Self {
        Arena {
            nodes: RefCell::new(Vec::new()),
        }
    }

    fn alloc(&self, k: NodeKind<'a>) -> u32 {
        let mut nodes = self.nodes.borrow_mut();
        nodes.push(k);
        (nodes.len() - 1) as u32
    }

    fn doc(&'a self, id: u32) -> Doc<'a> {
        Doc { arena: self, id }
    }

    pub fn nil(&'a self) -> Doc<'a> {
        self.doc(self.alloc(NodeKind::Nil))
    }

    pub fn fail(&'a self) -> Doc<'a> {
        self.doc(self.alloc(NodeKind::Fail))
    }

    pub fn text<S: Into<Cow<'a, str>>>(&'a self, s: S) -> Doc<'a> {
        let s = s.into();
        if s.is_empty() {
            return self.nil();
        }
        self.doc(self.alloc(NodeKind::Text(s)))
    }

    pub fn repr<S: fmt::Display>(&'a self, s: S) -> Doc<'a> {
        self.text(s.to_string())
    }

    pub fn space(&'a self) -> Doc<'a> {
        self.text(" ")
    }

    pub fn weak_space(&'a self) -> Doc<'a> {
        self.doc(self.alloc(NodeKind::WeakSpace))
    }

    pub fn weak_line(&'a self) -> Doc<'a> {
        self.doc(self.alloc(NodeKind::WeakLine))
    }

    pub fn soft_line_or_space(&'a self) -> Doc<'a> {
        self.softline()
    }

    /// An unconditional line break (alias of [`Arena::hardline`]).
    pub fn hard_line(&'a self) -> Doc<'a> {
        self.hardline()
    }

    /// Text with embedded line breaks: emitted verbatim; continuation lines are
    /// dedented to the root and the node cannot be laid out flat.
    pub fn multiline_text<S: Into<Cow<'a, str>>>(&'a self, data: S) -> Doc<'a> {
        let data = data.into();
        if data.is_empty() {
            return self.nil();
        }
        if !data.contains('\n') && !data.contains('\r') {
            return self.text(data);
        }
        self.doc(self.alloc(NodeKind::MultilineText(data)))
    }

    pub fn hardline(&'a self) -> Doc<'a> {
        self.doc(self.alloc(NodeKind::HardLine))
    }

    /// Becomes a space when in flat mode, a newline when broken.
    pub fn line(&'a self) -> Doc<'a> {
        self.hardline().flat_alt(self.space())
    }

    /// Becomes nothing when flat, a newline when broken.
    pub fn line_(&'a self) -> Doc<'a> {
        self.hardline().flat_alt(self.nil())
    }

    pub fn softline(&'a self) -> Doc<'a> {
        self.line().group()
    }

    pub fn softline_(&'a self) -> Doc<'a> {
        self.line_().group()
    }

    pub fn spaces(&'a self, n: usize) -> Doc<'a> {
        self.text(" ".repeat(n))
    }

    pub fn concat<I, T>(&'a self, docs: I) -> Doc<'a>
    where
        I: IntoIterator<Item = T>,
        T: IntoDoc<'a>,
    {
        let docs: Vec<Doc<'a>> = docs.into_iter().map(|d| d.into_doc(self)).collect();
        self.concat_balanced(&docs)
    }

    fn concat_balanced(&'a self, docs: &[Doc<'a>]) -> Doc<'a> {
        match docs.len() {
            0 => self.nil(),
            1 => docs[0],
            n => {
                let mid = n / 2;
                let l = self.concat_balanced(&docs[..mid]);
                let r = self.concat_balanced(&docs[mid..]);
                self.doc(self.alloc(NodeKind::Append(l.id, r.id)))
            }
        }
    }

    pub fn intersperse<I, T, S>(&'a self, docs: I, sep: S) -> Doc<'a>
    where
        I: IntoIterator<Item = T>,
        T: IntoDoc<'a>,
        S: IntoDoc<'a>,
    {
        let sep = sep.into_doc(self);
        let mut out = Vec::new();
        let mut first = true;
        for d in docs {
            if !first {
                out.push(sep);
            }
            first = false;
            out.push(d.into_doc(self));
        }
        self.concat(out)
    }
}

impl<'a> Default for Arena<'a> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a> Doc<'a> {
    pub fn nil(self) -> Doc<'a> {
        self.arena.nil()
    }
    pub fn text<S: Into<Cow<'a, str>>>(self, s: S) -> Doc<'a> {
        self.arena.text(s)
    }
    pub fn space(self) -> Doc<'a> {
        self.arena.space()
    }
    pub fn hardline(self) -> Doc<'a> {
        self.arena.hardline()
    }
    pub fn line(self) -> Doc<'a> {
        self.arena.line()
    }
    pub fn line_(self) -> Doc<'a> {
        self.arena.line_()
    }
    pub fn softline(self) -> Doc<'a> {
        self.arena.softline()
    }
    pub fn softline_(self) -> Doc<'a> {
        self.arena.softline_()
    }
    pub fn fail(self) -> Doc<'a> {
        self.arena.fail()
    }

    fn wrap(self, make: impl FnOnce(u32) -> NodeKind<'a>) -> Doc<'a> {
        self.arena.doc(self.arena.alloc(make(self.id)))
    }

    pub fn append<D: IntoDoc<'a>>(self, other: D) -> Doc<'a> {
        let other = other.into_doc(self.arena);
        if matches!(self.arena.kind(self.id), NodeKind::Nil) {
            return other;
        }
        if matches!(other.arena.kind(other.id), NodeKind::Nil) {
            return self;
        }
        self.arena
            .doc(self.arena.alloc(NodeKind::Append(self.id, other.id)))
    }

    pub fn group(self) -> Doc<'a> {
        match self.arena.kind(self.id) {
            NodeKind::Nil | NodeKind::Text(_) | NodeKind::Group(_) => self,
            _ => self.wrap(NodeKind::Group),
        }
    }

    pub fn flatten(self) -> Doc<'a> {
        match self.arena.kind(self.id) {
            NodeKind::Nil | NodeKind::Text(_) | NodeKind::Flatten(_) => self,
            NodeKind::HardLine => self.arena.fail(),
            _ => self.wrap(NodeKind::Flatten),
        }
    }

    /// `self` when broken, `that` when flat.
    pub fn flat_alt<D: IntoDoc<'a>>(self, that: D) -> Doc<'a> {
        let that = that.into_doc(self.arena);
        self.arena.doc(
            self.arena
                .alloc(NodeKind::BreakOrFlat(self.id, that.id)),
        )
    }

    pub fn when_group_break(self) -> Doc<'a> {
        let nil = self.arena.nil();
        self.flat_alt(nil)
    }

    pub fn when_group_flat(self) -> Doc<'a> {
        let nil = self.arena.nil();
        nil.flat_alt(self)
    }

    pub fn nest(self, off: isize) -> Doc<'a> {
        if off == 0 {
            return self;
        }
        match self.arena.kind(self.id) {
            NodeKind::Nil => self,
            _ => self.arena.doc(self.arena.alloc(NodeKind::Nest(off, self.id))),
        }
    }

    pub fn align(self) -> Doc<'a> {
        match self.arena.kind(self.id) {
            NodeKind::Nil | NodeKind::Align(_) => self,
            _ => self.wrap(NodeKind::Align),
        }
    }

    pub fn dedent_to_root(self) -> Doc<'a> {
        match self.arena.kind(self.id) {
            NodeKind::Nil | NodeKind::DedentToRoot(_) => self,
            _ => self.wrap(NodeKind::DedentToRoot),
        }
    }

    pub fn union<D: IntoDoc<'a>>(self, other: D) -> Doc<'a> {
        let other = other.into_doc(self.arena);
        self.arena
            .doc(self.arena.alloc(NodeKind::Union(self.id, other.id)))
    }

    pub fn partial_union<D: IntoDoc<'a>>(self, other: D) -> Doc<'a> {
        let other = other.into_doc(self.arena);
        self.arena
            .doc(self.arena.alloc(NodeKind::PartialUnion(self.id, other.id)))
    }

    pub fn as_line_suffix(self) -> Doc<'a> {
        match self.arena.kind(self.id) {
            NodeKind::Nil | NodeKind::LineSuffix(_) => self,
            _ => self.wrap(NodeKind::LineSuffix),
        }
    }

    pub fn enclose<L: IntoDoc<'a>, R: IntoDoc<'a>>(self, l: L, r: R) -> Doc<'a> {
        let l = l.into_doc(self.arena);
        let r = r.into_doc(self.arena);
        l.append(self).append(r)
    }

    pub fn parens(self) -> Doc<'a> {
        self.enclose("(", ")")
    }
    pub fn brackets(self) -> Doc<'a> {
        self.enclose("[", "]")
    }
    pub fn braces(self) -> Doc<'a> {
        self.enclose("{", "}")
    }

    pub fn repeat(self, n: usize) -> Doc<'a> {
        if n == 1 {
            return self;
        }
        if n == 0 {
            return self.arena.nil();
        }
        let mut docs = Vec::with_capacity(n);
        for _ in 0..n {
            docs.push(self);
        }
        self.arena.concat(docs)
    }

    pub fn render_fmt<W: fmt::Write>(self, width: usize, out: &mut W) -> fmt::Result {
        self.render_fmt_with(RenderOptions::new(width), out)
    }

    pub fn render_fmt_with<W: fmt::Write>(
        self,
        options: RenderOptions,
        out: &mut W,
    ) -> fmt::Result {
        let s = self.render_string_with(options)?;
        out.write_str(&s)
    }

    pub fn render_string(self, width: usize) -> Result<String, fmt::Error> {
        self.render_string_with(RenderOptions::new(width))
    }

    pub fn render_string_with(self, options: RenderOptions) -> Result<String, fmt::Error> {
        // Deep documents (left-deep append chains for whole files) need a big stack.
        struct SendDoc<'a>(Doc<'a>);
        // SAFETY: during rendering the arena is only read through shared references.
        unsafe impl Send for SendDoc<'_> {}
        impl SendDoc<'_> {
            fn run(self, options: RenderOptions) -> Result<String, fmt::Error> {
                self.0.render_string_inner(options)
            }
        }
        let sd = SendDoc(self);
        std::thread::scope(|s| {
            std::thread::Builder::new()
                .stack_size(512 * 1024 * 1024)
                .spawn_scoped(s, move || sd.run(options))
                .map_err(|_| fmt::Error)?
                .join()
                .map_err(|_| fmt::Error)?
        })
    }

    fn render_string_inner(self, options: RenderOptions) -> Result<String, fmt::Error> {
        let mut res = Resolver {
            arena: self.arena,
            width: options.width as u32,
            cache: HashMap::new(),
        };
        let frontier = res.resolve(self.id, 0, 0, Mode::Break);
        if frontier.is_empty() {
            return Err(fmt::Error);
        }
        let mut r = Render {
            res: &res,
            out: String::new(),
            suffixes: Vec::new(),
            pending_indent: None,
            pending_weak: 0,
            line_ending: options.line_ending,
            eager_indent: matches!(options.indentation_policy, IndentationPolicy::Eager),
            line_has_content: false,
        };
        r.emit(self.id, 0, 0, Mode::Break, 0);
        r.flush_suffixes();
        Ok(r.out)
    }

    pub fn print(self, width: usize) -> PrettyFmt<'a> {
        PrettyFmt {
            doc: self,
            options: RenderOptions::new(width),
        }
    }

    pub fn print_with(self, options: RenderOptions) -> PrettyFmt<'a> {
        PrettyFmt { doc: self, options }
    }

    pub fn into_ref(&self) -> Doc<'a> {
        *self
    }

    /// True for `Nil` or `Text` nodes.
    pub fn is_atomic(&self) -> bool {
        self.arena
            .with_kind(self.id, |k| matches!(k, NodeKind::Nil | NodeKind::Text(_)))
    }
}

/// Configuration for a render pass.
#[derive(Clone, Copy, Debug)]
pub struct RenderOptions {
    pub width: usize,
    pub line_ending: LineEnding,
    pub indentation_policy: IndentationPolicy,
}

impl RenderOptions {
    pub const fn new(width: usize) -> Self {
        Self {
            width,
            line_ending: LineEnding::Lf,
            indentation_policy: IndentationPolicy::Eager,
        }
    }
    pub const fn with_width(mut self, width: usize) -> Self {
        self.width = width;
        self
    }
    pub const fn with_line_ending(mut self, ending: LineEnding) -> Self {
        self.line_ending = ending;
        self
    }
    pub const fn with_indentation_policy(mut self, policy: IndentationPolicy) -> Self {
        self.indentation_policy = policy;
        self
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LineEnding {
    #[default]
    Lf,
    Crlf,
}

impl LineEnding {
    pub fn as_str(self) -> &'static str {
        match self {
            LineEnding::Lf => "\n",
            LineEnding::Crlf => "\r\n",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum IndentationPolicy {
    #[default]
    Eager,
    Deferred,
}

pub struct PrettyFmt<'a> {
    doc: Doc<'a>,
    options: RenderOptions,
}

impl fmt::Display for PrettyFmt<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = self
            .doc
            .render_string_with(self.options)
            .map_err(|_| fmt::Error)?;
        f.write_str(&s)
    }
}

impl fmt::Debug for Doc<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.arena.debug_doc(self.id, f, 0)
    }
}

impl<'a, T: IntoDoc<'a>> std::ops::Add<T> for Doc<'a> {
    type Output = Doc<'a>;
    fn add(self, rhs: T) -> Doc<'a> {
        let rhs = rhs.into_doc(self.arena);
        self.append(rhs)
    }
}

impl<'a, T: IntoDoc<'a>> std::ops::AddAssign<T> for Doc<'a> {
    fn add_assign(&mut self, rhs: T) {
        let rhs = rhs.into_doc(self.arena);
        *self = self.append(rhs);
    }
}

impl<'a> Arena<'a> {
    fn kind(&self, id: u32) -> NodeKind<'a> {
        // Consumers only need owned text clones for Text nodes.
        match &self.nodes.borrow()[id as usize] {
            NodeKind::Nil => NodeKind::Nil,
            NodeKind::Fail => NodeKind::Fail,
            NodeKind::Text(s) => NodeKind::Text(s.clone()),
            NodeKind::MultilineText(s) => NodeKind::MultilineText(s.clone()),
            NodeKind::WeakSpace => NodeKind::WeakSpace,
            NodeKind::WeakLine => NodeKind::WeakLine,
            NodeKind::HardLine => NodeKind::HardLine,
            NodeKind::Append(a, b) => NodeKind::Append(*a, *b),
            NodeKind::LineSuffix(a) => NodeKind::LineSuffix(*a),
            NodeKind::Nest(o, a) => NodeKind::Nest(*o, *a),
            NodeKind::DedentToRoot(a) => NodeKind::DedentToRoot(*a),
            NodeKind::Align(a) => NodeKind::Align(*a),
            NodeKind::Flatten(a) => NodeKind::Flatten(*a),
            NodeKind::BreakOrFlat(a, b) => NodeKind::BreakOrFlat(*a, *b),
            NodeKind::Group(a) => NodeKind::Group(*a),
            NodeKind::Union(a, b) => NodeKind::Union(*a, *b),
            NodeKind::PartialUnion(a, b) => NodeKind::PartialUnion(*a, *b),
            NodeKind::ExpandParent => NodeKind::ExpandParent,
        }
    }

    fn with_kind<T>(&self, id: u32, f: impl FnOnce(&NodeKind<'a>) -> T) -> T {
        let nodes = self.nodes.borrow();
        f(&nodes[id as usize])
    }

    fn debug_doc(&self, id: u32, f: &mut fmt::Formatter<'_>, depth: usize) -> fmt::Result {
        if depth > 400 {
            return f.write_str("…");
        }
        struct D<'r, 'a> {
            arena: &'r Arena<'a>,
            id: u32,
            depth: usize,
        }
        impl fmt::Debug for D<'_, '_> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.arena.debug_doc(self.id, f, self.depth)
            }
        }
        let d = |id: u32| D {
            arena: self,
            id,
            depth: depth + 1,
        };
        match self.kind(id) {
            NodeKind::Nil => f.write_str("Nil"),
            NodeKind::Fail => f.write_str("Fail"),
            NodeKind::Text(s) => write!(f, "{:?}", s),
            NodeKind::MultilineText(s) => f.debug_tuple("MultilineText").field(&s).finish(),
            NodeKind::WeakSpace => f.write_str("WeakSpace"),
            NodeKind::WeakLine => f.write_str("WeakLine"),
            NodeKind::HardLine => f.write_str("HardLine"),
            NodeKind::Append(_, _) => {
                let mut seq = Vec::new();
                self.collect_sequence(id, &mut seq);
                let mut list = f.debug_list();
                for c in seq {
                    list.entry(&d(c));
                }
                list.finish()
            }
            NodeKind::LineSuffix(a) => f.debug_tuple("LineSuffix").field(&d(a)).finish(),
            NodeKind::Nest(o, a) => f.debug_tuple("Nest").field(&o).field(&d(a)).finish(),
            NodeKind::DedentToRoot(a) => f.debug_tuple("DedentToRoot").field(&d(a)).finish(),
            NodeKind::Align(a) => f.debug_tuple("Align").field(&d(a)).finish(),
            NodeKind::Flatten(a) => f.debug_tuple("Flatten").field(&d(a)).finish(),
            NodeKind::BreakOrFlat(a, b) => match (self.kind(a), self.kind(b)) {
                (NodeKind::HardLine, NodeKind::Text(t)) if t == " " => {
                    f.write_str("LineOrSpace")
                }
                (NodeKind::HardLine, NodeKind::Nil) => f.write_str("LineOrNil"),
                (_, NodeKind::Nil) => f.debug_tuple("WhenBreak").field(&d(a)).finish(),
                (NodeKind::Nil, _) => f.debug_tuple("WhenFlat").field(&d(b)).finish(),
                _ => f.debug_tuple("FlatOrBreak").field(&d(b)).field(&d(a)).finish(),
            },
            NodeKind::Group(a) => match self.kind(a) {
                NodeKind::BreakOrFlat(x, y) => match (self.kind(x), self.kind(y)) {
                    (NodeKind::HardLine, NodeKind::Text(t)) if t == " " => {
                        f.write_str("SoftLineOrSpace")
                    }
                    (NodeKind::HardLine, NodeKind::Nil) => f.write_str("SoftLineOrNil"),
                    _ => write_compact(f, self, a, "Group", depth),
                },
                NodeKind::Append(..) => write_compact(f, self, a, "Group", depth),
                _ => f.debug_tuple("Group").field(&d(a)).finish(),
            },
            NodeKind::Union(a, b) => f.debug_tuple("Union").field(&d(a)).field(&d(b)).finish(),
            NodeKind::PartialUnion(a, b) => f
                .debug_tuple("PartialUnion")
                .field(&d(a))
                .field(&d(b))
                .finish(),
            NodeKind::ExpandParent => f.write_str("ExpandParent"),
        }
    }

    fn collect_sequence(&self, id: u32, out: &mut Vec<u32>) {
        match self.kind(id) {
            NodeKind::Append(a, b) => {
                self.collect_sequence(a, out);
                self.collect_sequence(b, out);
            }
            _ => out.push(id),
        }
    }
}

fn write_compact(
    f: &mut fmt::Formatter<'_>,
    arena: &Arena<'_>,
    id: u32,
    name: &str,
    depth: usize,
) -> fmt::Result {
    if matches!(arena.kind(id), NodeKind::Append(..)) {
        f.write_str(name)?;
        f.write_str("(")?;
        arena.debug_doc(id, f, depth + 1)?;
        f.write_str(")")
    } else {
        f.write_str(name)?;
        f.write_str("(")?;
        arena.debug_doc(id, f, depth + 1)?;
        f.write_str(")")
    }
}

// ---------------------------------------------------------------------------
// Resolver
// ---------------------------------------------------------------------------

const TAG_LEAF: u8 = 0;
const TAG_UNARY: u8 = 1;
const TAG_CONCAT: u8 = 2;
const TAG_ALT: u8 = 3;

#[derive(Clone, Copy, Debug)]
struct Entry {
    cost: Cost,
    /// Column after the layout. 0 when the layout ends with a line break.
    end: u32,
    /// Whether the layout ends with a line break (the next doc starts at its own indent).
    brk: bool,
    /// Whether the layout emits nothing at all.
    empty: bool,
    #[allow(dead_code)]
    tag: u8,
    /// unary: child entry index; concat: left entry index; alt: branch (0 = preferred)
    x: u16,
    /// concat: right entry index; alt: child entry index in the chosen branch
    y: u16,
}

impl Entry {
    fn leaf(cost: Cost, end: u32) -> Entry {
        Entry {
            cost,
            end,
            brk: false,
            empty: false,
            tag: TAG_LEAF,
            x: 0,
            y: 0,
        }
    }
    fn unary(cost: Cost, end: u32, brk: bool, empty: bool, child: u16) -> Entry {
        Entry {
            cost,
            end,
            brk,
            empty,
            tag: TAG_UNARY,
            x: child,
            y: 0,
        }
    }
    fn concat(cost: Cost, end: u32, brk: bool, empty: bool, l: u16, r: u16) -> Entry {
        Entry {
            cost,
            end,
            brk,
            empty,
            tag: TAG_CONCAT,
            x: l,
            y: r,
        }
    }
    fn alt(cost: Cost, end: u32, brk: bool, empty: bool, branch: u8, child: u16) -> Entry {
        Entry {
            cost,
            end,
            brk,
            empty,
            tag: TAG_ALT,
            x: branch as u16,
            y: child,
        }
    }
}

type Frontier = Rc<Vec<Entry>>;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    id: u32,
    col: u32,
    indent: u32,
    mode: u8,
}

struct Resolver<'a> {
    arena: &'a Arena<'a>,
    width: u32,
    cache: HashMap<Key, Frontier>,
}

impl<'a> Resolver<'a> {
    fn overflow_cost(&self, col: u32, w: u32) -> (u64, u32) {
        let end = col.saturating_add(w);
        if end <= self.width {
            (0, end)
        } else if col >= self.width {
            ((end - col) as u64, end)
        } else {
            ((end - self.width) as u64 + OVERFLOW_LINE_PENALTY, end)
        }
    }

    fn text_frontier(&self, s: &str, col: u32) -> Frontier {
        let mut cost = Cost::ZERO;
        let mut cur = col;
        let mut first = true;
        for part in s.split('\n') {
            if !first {
                cost.lines += 1;
                cur = 0; // raw newline: no indentation
            }
            first = false;
            let w = UnicodeWidthStr::width(part) as u32;
            let (ov, end) = self.overflow_cost(cur, w);
            cost.overflow += ov;
            cur = end;
        }
        Rc::new(vec![Entry::leaf(cost, cur)])
    }

    fn multiline_frontier(&self, s: &str, col: u32) -> Frontier {
        let mut cost = Cost::ZERO;
        let mut cur = col;
        let mut first = true;
        for part in s.split('\n') {
            let part = part.strip_suffix('\r').unwrap_or(part);
            if !first {
                cost.lines += 1;
                cur = 0;
            }
            first = false;
            let w = UnicodeWidthStr::width(part) as u32;
            let (ov, end) = self.overflow_cost(cur, w);
            cost.overflow += ov;
            cur = end;
        }
        let mut e = Entry::leaf(cost, cur);
        e.brk = false;
        Rc::new(vec![e])
    }

    fn prune(mut v: Vec<Entry>) -> Frontier {
        v.sort_by(|a, b| a.cost.cmp(&b.cost).then(a.end.cmp(&b.end)));
        let mut out: Vec<Entry> = Vec::with_capacity(v.len());
        let mut min_end = u32::MAX;
        for e in v {
            if e.end < min_end {
                min_end = e.end;
                out.push(e);
            }
        }
        Rc::new(out)
    }

    fn resolve(&mut self, id: u32, col: u32, indent: u32, mode: Mode) -> Frontier {
        let key = Key {
            id,
            col,
            indent,
            mode: match mode {
                Mode::Break => 0,
                Mode::Flat => 1,
            },
        };
        if let Some(f) = self.cache.get(&key) {
            return f.clone();
        }
        let f = self.compute(id, col, indent, mode);
        self.cache.insert(key, f.clone());
        f
    }

    fn compute(&mut self, id: u32, col: u32, indent: u32, mode: Mode) -> Frontier {
        let kind = self.arena.kind(id);
        match kind {
            NodeKind::Nil => {
                let mut e = Entry::leaf(Cost::ZERO, col);
                e.empty = true;
                Rc::new(vec![e])
            }
            NodeKind::Fail => Rc::new(vec![]),
            NodeKind::Text(ref s) => self.text_frontier(s, col),
            NodeKind::MultilineText(ref s) => {
                if mode == Mode::Flat {
                    Rc::new(vec![])
                } else {
                    self.multiline_frontier(s, col)
                }
            }
            NodeKind::WeakSpace => {
                if col == indent {
                    let mut e = Entry::leaf(Cost::ZERO, col);
                    e.empty = true;
                    Rc::new(vec![e])
                } else {
                    self.text_frontier(" ", col)
                }
            }
            NodeKind::WeakLine => {
                if col == indent {
                    let mut e = Entry::leaf(Cost::ZERO, col);
                    e.empty = true;
                    Rc::new(vec![e])
                } else {
                    let overflow = if indent > self.width {
                        (indent - self.width) as u64 + OVERFLOW_LINE_PENALTY
                    } else {
                        0
                    };
                    let mut e = Entry::leaf(Cost { overflow, lines: 1 }, 0);
                    e.brk = true;
                    Rc::new(vec![e])
                }
            }
            NodeKind::HardLine => {
                if mode == Mode::Flat {
                    Rc::new(vec![])
                } else {
                    let overflow = if indent > self.width {
                        (indent - self.width) as u64 + OVERFLOW_LINE_PENALTY
                    } else {
                        0
                    };
                    let mut e = Entry::leaf(
                        Cost { overflow, lines: 1 },
                        0,
                    );
                    e.brk = true;
                    Rc::new(vec![e])
                }
            }
            NodeKind::ExpandParent => {
                if mode == Mode::Flat {
                    Rc::new(vec![])
                } else {
                    Rc::new(vec![Entry::leaf(Cost::ZERO, col)])
                }
            }
            NodeKind::Append(a, b) => {
                let fa = self.resolve(a, col, indent, mode);
                if fa.is_empty() {
                    return fa;
                }
                // Cache of fb per end column.
                let mut out = Vec::new();
                let mut fb_cache: HashMap<u32, Frontier> = HashMap::new();
                for (i, ea) in fa.iter().enumerate() {
                    let bcol = if ea.brk { indent } else { ea.end };
                    let fb = fb_cache
                        .entry(bcol)
                        .or_insert_with(|| self.resolve(b, bcol, indent, mode))
                        .clone();
                    for (j, eb) in fb.iter().enumerate() {
                        let empty = ea.empty && eb.empty;
                        let (end, brk) = if eb.empty {
                            (if ea.brk { 0 } else { ea.end }, ea.brk)
                        } else {
                            (eb.end, eb.brk)
                        };
                        out.push(Entry::concat(
                            ea.cost.add(eb.cost),
                            end,
                            brk,
                            empty,
                            i as u16,
                            j as u16,
                        ));
                    }
                }
                Self::prune(out)
            }
            NodeKind::Nest(off, inner) => {
                let ind = (indent as i64 + off as i64).max(0) as u32;
                self.unary(inner, col, ind, mode)
            }
            NodeKind::DedentToRoot(inner) => self.unary(inner, col, 0, mode),
            NodeKind::Align(inner) => self.unary(inner, col, col, mode),
            NodeKind::Flatten(inner) => self.unary(inner, col, indent, Mode::Flat),
            NodeKind::LineSuffix(inner) => self.unary(inner, col, indent, mode),
            NodeKind::BreakOrFlat(b, f) => {
                let inner = match mode {
                    Mode::Break => b,
                    Mode::Flat => f,
                };
                self.unary(inner, col, indent, mode)
            }
            NodeKind::Group(inner) => {
                if mode == Mode::Flat {
                    return self.unary(inner, col, indent, Mode::Flat);
                }
                let flat = self.resolve(inner, col, indent, Mode::Flat);
                let brk = self.resolve(inner, col, indent, Mode::Break);
                let mut out = Vec::with_capacity(flat.len() + brk.len());
                for (i, e) in flat.iter().enumerate() {
                    out.push(Entry::alt(e.cost, e.end, e.brk, e.empty, 0, i as u16));
                }
                for (i, e) in brk.iter().enumerate() {
                    out.push(Entry::alt(e.cost, e.end, e.brk, e.empty, 1, i as u16));
                }
                Self::prune(out)
            }
            NodeKind::Union(a, b) | NodeKind::PartialUnion(a, b) => {
                if mode == Mode::Flat {
                    return self.unary(a, col, indent, Mode::Flat);
                }
                let fa = self.resolve(a, col, indent, mode);
                let fb = self.resolve(b, col, indent, mode);
                let mut out = Vec::with_capacity(fa.len() + fb.len());
                for (i, e) in fa.iter().enumerate() {
                    out.push(Entry::alt(e.cost, e.end, e.brk, e.empty, 0, i as u16));
                }
                for (i, e) in fb.iter().enumerate() {
                    out.push(Entry::alt(e.cost, e.end, e.brk, e.empty, 1, i as u16));
                }
                Self::prune(out)
            }
        }
    }

    fn unary(&mut self, inner: u32, col: u32, indent: u32, mode: Mode) -> Frontier {
        let fi = self.resolve(inner, col, indent, mode);
        let out = fi
            .iter()
            .enumerate()
            .map(|(i, e)| Entry::unary(e.cost, e.end, e.brk, e.empty, i as u16))
            .collect();
        Rc::new(out)
    }

    fn frontier_at(&self, id: u32, col: u32, indent: u32, mode: Mode) -> Frontier {
        let key = Key {
            id,
            col,
            indent,
            mode: match mode {
                Mode::Break => 0,
                Mode::Flat => 1,
            },
        };
        self.cache.get(&key).cloned().unwrap_or_default()
    }
}

// ---------------------------------------------------------------------------
// Renderer (walk the chosen frontier entries top-down)
// ---------------------------------------------------------------------------

struct PendingSuffix {
    id: u32,
    col: u32,
    indent: u32,
    mode: Mode,
    idx: u16,
}

struct Render<'r, 'a> {
    res: &'r Resolver<'a>,
    out: String,
    suffixes: Vec<PendingSuffix>,
    pending_indent: Option<u32>,
    pending_weak: usize,
    line_ending: LineEnding,
    eager_indent: bool,
    line_has_content: bool,
}

impl<'r, 'a> Render<'r, 'a> {
    fn commit_pending(&mut self) {
        if let Some(ind) = self.pending_indent.take() {
            for _ in 0..ind {
                self.out.push(' ');
            }
            self.pending_weak = 0;
        } else if self.pending_weak > 0 {
            for _ in 0..self.pending_weak {
                self.out.push(' ');
            }
            self.pending_weak = 0;
        }
    }

    fn break_line(&mut self) {
        self.flush_suffixes();
        self.pending_indent = None;
        self.pending_weak = 0;
        self.line_has_content = false;
        self.out.push_str(self.line_ending.as_str());
    }

    fn flush_suffixes(&mut self) {
        if self.suffixes.is_empty() {
            return;
        }
        self.commit_pending();
        let pending: Vec<PendingSuffix> = self.suffixes.drain(..).collect();
        for p in pending {
            let mut sub = Render {
                res: self.res,
                out: String::new(),
                suffixes: Vec::new(),
                pending_indent: None,
                pending_weak: 0,
                line_ending: self.line_ending,
                eager_indent: self.eager_indent,
                line_has_content: false,
            };
            sub.emit(p.id, p.col, p.indent, p.mode, p.idx);
            sub.flush_suffixes();
            self.out.push_str(&sub.out);
        }
    }

    fn child_end(&self, id: u32, col: u32, indent: u32, mode: Mode, idx: u16) -> u32 {
        self.res.frontier_at(id, col, indent, mode)[idx as usize].end
    }

    fn emit(&mut self, id: u32, col: u32, indent: u32, mode: Mode, idx: u16) {
        let kind = self.res.arena.kind(id);
        match kind {
            NodeKind::Nil | NodeKind::Fail => {}
            NodeKind::Text(ref s) => {
                let _ = indent;
                self.commit_pending();
                self.out.push_str(s);
                self.line_has_content = true;
            }
            NodeKind::MultilineText(ref s) => {
                let _ = indent;
                if !s.is_empty() {
                    self.commit_pending();
                    self.out.push_str(s);
                    self.line_has_content = !s.ends_with('\n');
                }
            }
            NodeKind::WeakSpace => {
                if self.pending_indent.is_none() {
                    self.pending_weak += 1;
                }
            }
            NodeKind::WeakLine => {
                if self.line_has_content {
                    self.break_line();
                    if self.eager_indent {
                        for _ in 0..indent {
                            self.out.push(' ');
                        }
                    } else {
                        self.pending_indent = Some(indent);
                    }
                }
            }
            NodeKind::HardLine => {
                self.break_line();
            }
            NodeKind::ExpandParent => {}
            NodeKind::Append(a, b) => {
                let entry = self.res.frontier_at(id, col, indent, mode)[idx as usize];
                let ea_entry = self.res.frontier_at(a, col, indent, mode)[entry.x as usize];
                let bcol = if ea_entry.brk { indent } else { ea_entry.end };
                self.emit(a, col, indent, mode, entry.x);
                if ea_entry.brk {
                    if self.eager_indent {
                        for _ in 0..indent {
                            self.out.push(' ');
                        }
                    } else {
                        self.pending_indent = Some(indent);
                    }
                    self.pending_weak = 0;
                    self.line_has_content = false;
                }
                self.emit(b, bcol, indent, mode, entry.y);
            }
            NodeKind::Nest(off, inner) => {
                let ind = (indent as i64 + off as i64).max(0) as u32;
                let entry = self.res.frontier_at(id, col, indent, mode)[idx as usize];
                self.emit(inner, col, ind, mode, entry.x);
            }
            NodeKind::DedentToRoot(inner) => {
                let entry = self.res.frontier_at(id, col, indent, mode)[idx as usize];
                self.emit(inner, col, 0, mode, entry.x);
            }
            NodeKind::Align(inner) => {
                let entry = self.res.frontier_at(id, col, indent, mode)[idx as usize];
                self.emit(inner, col, col, mode, entry.x);
            }
            NodeKind::Flatten(inner) => {
                let entry = self.res.frontier_at(id, col, indent, mode)[idx as usize];
                self.emit(inner, col, indent, Mode::Flat, entry.x);
            }
            NodeKind::LineSuffix(inner) => {
                let entry = self.res.frontier_at(id, col, indent, mode)[idx as usize];
                self.line_has_content = true;
                self.suffixes.push(PendingSuffix {
                    id: inner,
                    col,
                    indent,
                    mode,
                    idx: entry.x,
                });
            }
            NodeKind::BreakOrFlat(b, f) => {
                let entry = self.res.frontier_at(id, col, indent, mode)[idx as usize];
                let inner = match mode {
                    Mode::Break => b,
                    Mode::Flat => f,
                };
                self.emit(inner, col, indent, mode, entry.x);
            }
            NodeKind::Group(inner) => {
                let entry = self.res.frontier_at(id, col, indent, mode)[idx as usize];
                match mode {
                    Mode::Flat => {
                        // unary path
                        self.emit(inner, col, indent, Mode::Flat, entry.x);
                    }
                    Mode::Break => {
                        let branch_mode = if entry.x == 0 { Mode::Flat } else { Mode::Break };
                        self.emit(inner, col, indent, branch_mode, entry.y);
                    }
                }
            }
            NodeKind::Union(a, b) | NodeKind::PartialUnion(a, b) => {
                let entry = self.res.frontier_at(id, col, indent, mode)[idx as usize];
                match mode {
                    Mode::Flat => {
                        // unary path over `a`
                        let _ = b;
                        self.emit(a, col, indent, Mode::Flat, entry.x);
                    }
                    Mode::Break => {
                        let (inner, child) = if entry.x == 0 { (a, entry.y) } else { (b, entry.y) };
                        self.emit(inner, col, indent, mode, child);
                    }
                }
            }
        }
    }
}
