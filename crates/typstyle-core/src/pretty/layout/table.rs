//! Collects table and grid cells into rows aligned by a fixed column count.
//!
//! Comments and blank lines form their own rows instead of being reflowed.

use std::io;

use prettyless::RenderOptions;

use crate::pretty::prelude::*;

/// Collects table or grid cells and reflows them into rows of a fixed column count.
pub struct TableCollector<'a> {
    /// The arena that the row documents are allocated in.
    arena: &'a Arena<'a>,
    /// When columns == 0, we will not reflow cells.
    columns: usize,

    /// The rows of the table. Each row is either a list of cells, a block, or a comment.
    rows: Vec<Row<'a>>,
    /// A buffer for cell docs in the current row.
    current_row_cells: Vec<ArenaDoc<'a>>,
}

/// A row of the collected table.
enum Row<'a> {
    /// A row of cells joined by commas.
    Cells {
        /// The combined doc of the cells in this row.
        doc: ArenaDoc<'a>,
        /// Whether an additional line break can be added after this row.
        auto_break: bool,
    },
    /// A blocky arg that occupies the entire row.
    Block(ArenaDoc<'a>),
    /// A comment occupying its own row.
    Comment(ArenaDoc<'a>),
    /// A blank line preserved from the source.
    Linebreak,
}

impl<'a> TableCollector<'a> {
    /// Creates a collector that reflows cells into rows of [`Self::columns`] cells.
    ///
    /// With `columns == 0`, cells are not reflowed; rows are only flushed at source
    /// line breaks.
    pub fn new(arena: &'a Arena<'a>, columns: usize) -> Self {
        Self {
            columns,
            rows: vec![],
            current_row_cells: Vec::with_capacity(columns.max(2)),
            arena,
        }
    }

    /// Pushes a cell, flushing the current row once it holds [`Self::columns`] cells.
    pub fn push_cell(&mut self, doc: ArenaDoc<'a>) {
        self.current_row_cells.push(doc);
        if self.current_row_cells.len() == self.columns {
            self.flush_cells();
        }
    }

    /// Pushes a row that occupies an entire line, flushing any pending cells first.
    pub fn push_row(&mut self, doc: ArenaDoc<'a>) {
        self.flush_cells();
        self.rows.push(Row::Block(doc));
    }

    /// Pushes a comment as its own row, suppressing the automatic break after the
    /// previous row.
    pub fn push_comment(&mut self, doc: ArenaDoc<'a>) {
        self.flush_cells();
        self.disable_last_auto_break();
        self.rows.push(Row::Comment(doc));
    }

    /// Records `n` source line breaks between cells.
    ///
    /// A single break flushes the pending cells only when not reflowing
    /// ([`Self::columns`] is 0); multiple breaks also insert a blank line and
    /// suppress the automatic break after the previous row.
    pub fn push_newline(&mut self, n: usize) {
        if n == 1 && self.columns == 0 || n > 1 {
            self.flush_cells();
        }
        if n > 1 {
            self.disable_last_auto_break();
            self.rows.push(Row::Linebreak);
        }
    }

    /// Flushes the pending cells into a row joined by commas and optional line breaks.
    fn flush_cells(&mut self) {
        if !self.current_row_cells.is_empty() {
            let sep = (self.arena.text(",") + self.arena.line()).into_ref();
            self.rows.push(Row::Cells {
                doc: self.arena.intersperse(
                    std::mem::replace(
                        &mut self.current_row_cells,
                        Vec::with_capacity(self.columns.max(2)),
                    ),
                    sep,
                ),
                auto_break: self.columns > 1,
            });
        }
    }

    /// Suppresses the optional line break after the last cells row.
    fn disable_last_auto_break(&mut self) {
        if let Some(Row::Cells { auto_break, .. }) = self.rows.last_mut() {
            *auto_break = false;
        }
    }

    /// Builds the final document, joining rows with hard line breaks and dropping
    /// trailing blank lines.
    pub fn collect(mut self, options: RenderOptions) -> ArenaDoc<'a> {
        self.flush_cells();
        while matches!(self.rows.last(), Some(Row::Linebreak)) {
            self.rows.pop();
        }
        let arena = self.arena;
        let num_rows = self.rows.len();
        let mut previous_flat_row: Option<ArenaDoc<'a>> = None;
        let rows = self.rows.into_iter().enumerate().map(|(i, row)| {
            let previous = previous_flat_row.take();
            match row {
                Row::Cells {
                    mut doc,
                    auto_break,
                } => {
                    doc += if num_rows == 1 {
                        arena.text(",").when_group_break()
                    } else {
                        arena.text(",")
                    };
                    let mut leading_margin = arena.nil();
                    if self.columns > 1 && num_rows > 1 {
                        let flat = doc.clone().flatten().partial_union(arena.fail()).into_ref();
                        previous_flat_row = Some(flat.clone());
                        if let Some(previous) = previous {
                            leading_margin = arena.on_nesting(move |indent| {
                                // Both groups start on their own line at this nesting.
                                // A broken predecessor already inserts a trailing margin.
                                let options =
                                    options.with_width(options.width.saturating_sub(indent));
                                if previous.render_with(options, &mut io::sink()).is_ok()
                                    && flat.render_with(options, &mut io::sink()).is_err()
                                {
                                    arena.hard_line().into_doc()
                                } else {
                                    arena.nil().into_doc()
                                }
                            });
                        }
                    }
                    if i + 1 < num_rows && auto_break {
                        doc += arena.line_();
                    }
                    leading_margin + doc.group()
                }
                Row::Block(doc) => doc + arena.text(","),
                Row::Comment(doc) => doc,
                Row::Linebreak => arena.nil(),
            }
        });
        arena.intersperse(rows, hard_line())
    }
}

#[cfg(test)]
mod tests {
    use crate::{Config, Typstyle};

    #[test]
    fn separates_short_and_multiline_table_rows() {
        let input = "\
#table(columns: 2,
  [a], [b],
  [a moderately long description], [another long description],
  [one more extended description], [the final long description],
  [c], [d],
)
";
        let expected = "\
#table(
  columns: 2,
  [a], [b],

  [a moderately long description],
  [another long description],

  [one more extended description],
  [the final long description],

  [c], [d],
)
";
        let formatter = Typstyle::new(Config::new().with_width(40));

        let formatted = formatter.format_text(input).render().unwrap();
        assert_eq!(formatted, expected);
        assert_eq!(
            formatter.format_text(&formatted).render().unwrap(),
            formatted
        );
    }

    #[test]
    fn table_pretty_ir_grows_with_row_count() {
        let formatter = Typstyle::default();
        let pretty_ir_len = |row_count| {
            let rows = "  [short], [cell],\n".repeat(row_count);
            let input = format!("#table(columns: 2,\n{rows})\n");
            formatter.format_text(input).render_ir().unwrap().len()
        };

        assert!(pretty_ir_len(8) < 3 * pretty_ir_len(4));
    }
}
