//! Converts small code constructs: identifiers, list items, arguments, parameters, and
//! patterns.

use typst_syntax::ast::*;

use super::{Context, Format, PrettyPrinter, prelude::*};

impl<'a> Format<'a> for Ident<'a> {
    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, _ctx: Context) -> ArenaDoc<'a> {
        p.trivia(self.to_untyped())
    }
}

impl<'a> Format<'a> for ArrayItem<'a> {
    fn format(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.format_checked(ctx, self)
    }

    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        match self {
            ArrayItem::Pos(v) => v.format_unchecked(p, ctx),
            ArrayItem::Spread(v) => v.format_unchecked(p, ctx),
        }
    }
}

impl<'a> Format<'a> for DictItem<'a> {
    fn format(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.format_checked(ctx, self)
    }

    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        match self {
            DictItem::Named(v) => v.format_unchecked(p, ctx),
            DictItem::Keyed(v) => v.format_unchecked(p, ctx),
            DictItem::Spread(v) => v.format_unchecked(p, ctx),
        }
    }
}

impl<'a> Format<'a> for Arg<'a> {
    fn format(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.format_checked(ctx, self)
    }

    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        match self {
            Arg::Pos(v) => v.format_unchecked(p, ctx),
            Arg::Named(v) => v.format_unchecked(p, ctx),
            Arg::Spread(v) => v.format_unchecked(p, ctx),
        }
    }
}

impl<'a> Format<'a> for Param<'a> {
    fn format(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.format_checked(ctx, self)
    }

    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        match self {
            Param::Pos(v) => v.format_unchecked(p, ctx),
            Param::Named(v) => v.format_unchecked(p, ctx),
            Param::Spread(v) => v.format_unchecked(p, ctx),
        }
    }
}

impl<'a> Format<'a> for Pattern<'a> {
    fn format(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.format_checked(ctx, self)
    }

    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        match self {
            Pattern::Normal(v) => v.format_unchecked(p, ctx),
            Pattern::Placeholder(_) => p.literal("_"),
            Pattern::Destructuring(v) => v.format_unchecked(p, ctx),
            Pattern::Parenthesized(v) => v.format_unchecked(p, ctx),
        }
    }
}

impl<'a> Format<'a> for DestructuringItem<'a> {
    fn format(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        p.format_checked(ctx, self)
    }

    fn format_unchecked(self, p: &'a PrettyPrinter<'a>, ctx: Context) -> ArenaDoc<'a> {
        match self {
            DestructuringItem::Spread(v) => v.format_unchecked(p, ctx),
            DestructuringItem::Named(v) => v.format_unchecked(p, ctx),
            DestructuringItem::Pattern(v) => v.format_unchecked(p, ctx),
        }
    }
}

impl<'a> PrettyPrinter<'a> {
    /// Converts a pattern, checking first whether its formatting is disabled.
    pub fn convert_pattern(&'a self, ctx: Context, pattern: Pattern<'a>) -> ArenaDoc<'a> {
        pattern.format(self, ctx)
    }
}
