/// This module provides functionality to format Typst files either in-place or by checking
/// their formatting via standard input/output.
///
/// Adapted from: https://github.com/astral-sh/ruff/blob/main/crates/ruff_linter/src/fs.rs
mod range;

use std::{
    io::Read,
    path::{Path, PathBuf},
    time::Instant,
};

use anyhow::{Context, Result, bail};
use itertools::Itertools;
use log::{debug, error, info, warn};
use typst_syntax::Source;
use typstyle_core::{Config, LineEnding, MathFormatting, Typstyle, WrapMode, format_ast};
use walkdir::{DirEntry, WalkDir};

pub use self::range::LineRange;
use crate::{
    ExitStatus,
    cli::{CliArguments, LineEndingMode, MathFormattingMode, StyleArgs, WrapTextMode},
    diff::SourceDiff,
    fs,
};

/// The mode in which the formatter reports and writes results.
#[derive(Debug, Clone, Copy)]
pub(crate) enum FormatMode {
    /// Write the formatted contents back to the file.
    Write,
    /// Check if the file is formatted, but do not write the formatted contents back.
    Check,
    /// Show unified diff of what formatting changes would be made.
    Diff,
}

impl FormatMode {
    /// Determines the mode from the CLI arguments: check wins over diff.
    pub(crate) fn from_cli(cli: &CliArguments) -> Self {
        if cli.check {
            FormatMode::Check
        } else if cli.diff {
            FormatMode::Diff
        } else {
            FormatMode::Write
        }
    }
}

impl StyleArgs {
    /// Converts the style options into the formatter's [`Config`].
    pub fn to_config(&self) -> Config {
        Config {
            max_width: self.line_width,
            tab_spaces: self.indent_width,
            line_ending: match self.line_ending {
                LineEndingMode::Lf => LineEnding::Lf,
                LineEndingMode::Crlf => LineEnding::Crlf,
                LineEndingMode::Preserve => LineEnding::Preserve,
            },
            reorder_import_items: !self.no_reorder_import_items,
            wrap_mode: match self.wrap_text {
                WrapTextMode::None => WrapMode::None,
                WrapTextMode::Fill => WrapMode::Fill,
                WrapTextMode::Sentence => WrapMode::Sentence,
                WrapTextMode::FillSentence => WrapMode::FillSentence,
            },
            math_formatting: match self.math_formatting {
                MathFormattingMode::Full => MathFormatting::Full,
                MathFormattingMode::Unaligned => MathFormatting::Unaligned,
                MathFormattingMode::Preserve => MathFormatting::Preserve,
            },
            ..Default::default()
        }
    }
}

/// Formats the input from stdin, returning the resulting exit status.
///
/// In check or diff mode, returns [`ExitStatus::Failure`] if the input would
/// be reformatted.
pub fn format_stdin(args: &CliArguments) -> Result<ExitStatus> {
    let typstyle = Typstyle::new(args.style.to_config());

    format_one(None, &typstyle, args).map(|res| match res {
        FormatResult::Formatted(_) if args.check || args.diff => ExitStatus::Failure,
        FormatResult::Formatted(_) => ExitStatus::Success,
        FormatResult::Unchanged => ExitStatus::Success,
        FormatResult::Erroneous => ExitStatus::Failure,
    })
}

/// Formats all Typst files under the given input paths.
///
/// Logs a summary of the run and returns [`ExitStatus::Failure`] in check or
/// diff mode if any file would be reformatted.
pub fn format(args: &CliArguments) -> Result<ExitStatus> {
    #[derive(Default)]
    struct Summary {
        format_count: usize,
        unchanged_count: usize,
        error_count: usize,
        parse_error_count: usize,
    }
    let mut summary = Summary::default();

    let mode = FormatMode::from_cli(args);
    let paths = resolve_typst_files(&args.input);
    if paths.is_empty() {
        warn!("No Typst files found under the given path(s).");
        return Ok(ExitStatus::Success);
    }

    let typstyle = Typstyle::new(args.style.to_config());

    let start_time = Instant::now();
    for file in paths {
        let res = format_one(Some(&file), &typstyle, args).unwrap_or_else(|e| {
            error!("{e}");
            summary.error_count += 1;
            FormatResult::Erroneous
        });

        // Check if the content is already well-formatted (unchanged)
        match res {
            FormatResult::Formatted(_) => summary.format_count += 1,
            FormatResult::Erroneous => summary.parse_error_count += 1,
            FormatResult::Unchanged => summary.unchanged_count += 1,
        }
    }
    let duration = start_time.elapsed();

    fn num_files(num: usize) -> String {
        if num > 1 {
            format!("{num} files")
        } else {
            format!("{num} file")
        }
    }

    match mode {
        FormatMode::Write => debug!(
            "Successfully formatted {} ({} unchanged) in {:?}",
            num_files(summary.format_count),
            summary.unchanged_count,
            duration
        ),
        FormatMode::Check => debug!(
            "{} would be reformatted ({} already formatted), checked in {:?}",
            num_files(summary.format_count),
            summary.unchanged_count,
            duration
        ),
        FormatMode::Diff => debug!(
            "{} would be reformatted ({} already formatted), checked with diff in {:?}",
            num_files(summary.format_count),
            summary.unchanged_count,
            duration
        ),
    }
    if summary.error_count > 0 {
        // Syntax errors are not counted here.
        bail!(
            "failed to format {} due to IO error",
            num_files(summary.error_count)
        );
    }

    Ok(match mode {
        _ if summary.parse_error_count > 0 => ExitStatus::Failure,
        FormatMode::Check | FormatMode::Diff if summary.format_count > 0 => ExitStatus::Failure,
        _ => ExitStatus::Success,
    })
}

/// Formats a single `.typ` file, or stdin if no path is given.
///
/// Depending on the mode, prints the result to stdout, writes it back to the
/// file in place, reports it in check mode, or prints a unified diff. Unchanged
/// and erroneous inputs are echoed unchanged to stdout for piping.
fn format_one(
    input: Option<&Path>,
    typstyle: &Typstyle,
    args: &CliArguments,
) -> Result<FormatResult> {
    let use_stdout = !args.inplace && !args.check && !args.diff;
    let unformatted = get_input(input)?;

    let res = format_debug(&unformatted, typstyle, args)?;
    match &res {
        FormatResult::Formatted(res) => {
            if args.inplace {
                // We have already validated that the input is Some.
                write_back(input.unwrap(), res)?;
            } else if args.check {
                if let Some(path) = input {
                    info!("Would reformat: {}", fs::relativize_path(path));
                } else {
                    // For stdin, we don't output anything in check mode
                    // just rely on the exit code
                }
            } else if args.diff {
                print_unified_diff(&unformatted, res, input);
            } else {
                print!("{res}");
            }
        }
        FormatResult::Unchanged => {
            if use_stdout {
                print!("{unformatted}");
            }
        }
        FormatResult::Erroneous => {
            if use_stdout {
                print!("{unformatted}"); // still prints the original content to enable piping
            }
            if let Some(path) = input {
                warn!(
                    "Failed to parse {}. The source is erroneous.",
                    fs::relativize_path(path)
                );
            } else {
                warn!("Failed to parse stdin. The source is erroneous.");
            }
        }
    }
    Ok(res)
}

/// The outcome of formatting one input.
enum FormatResult {
    /// The formatted content, which differs from the original.
    Formatted(String),
    /// The input is already formatted.
    Unchanged,
    /// The input cannot be parsed and was left as is.
    Erroneous,
}

/// Formats one source while printing the debug output selected by the options.
///
/// Prints the AST, the pretty IR, and the elapsed time if requested, and
/// reports [`FormatResult::Erroneous`] if the source cannot be rendered.
/// Selecting line ranges reformats only those ranges, but the returned content
/// is always the complete source so it can be fed back to the caller.
fn format_debug(content: &str, typstyle: &Typstyle, args: &CliArguments) -> Result<FormatResult> {
    let source = Source::detached(content);
    let root = source.root();
    if args.debug.ast {
        println!("{}", format_ast(root));
    }

    let start_time = Instant::now();
    let res = if args.lines.is_empty() {
        let f = typstyle.format_source(source);
        if args.debug.pretty_doc {
            match f.render_ir() {
                Ok(ir) => println!("{ir}"),
                Err(e) => error!("Failed to render IR: {e}"),
            }
        }
        let Ok(res) = f.render() else {
            return Ok(FormatResult::Erroneous);
        };
        res
    } else {
        let Some(out) = range::format(&source, typstyle, &args.lines)? else {
            return Ok(FormatResult::Erroneous);
        };
        out
    };

    if args.debug.timing {
        println!("Formatting completed in {:?}", start_time.elapsed());
    }

    // Compare `res` with `content` to perform CI checks
    Ok(if res != content {
        FormatResult::Formatted(res)
    } else {
        FormatResult::Unchanged
    })
}

/// Reads the input from the given file, or from stdin if no path is given.
fn get_input(input: Option<&Path>) -> Result<String> {
    match input {
        Some(path) => std::fs::read_to_string(path)
            .with_context(|| format!("failed to read {}", path.display())),
        None => {
            let mut buffer = String::new();
            std::io::stdin()
                .read_to_string(&mut buffer)
                .with_context(|| "failed to read from stdin")?;
            Ok(buffer)
        }
    }
}

/// Writes the formatted content back to the file.
fn write_back(path: &Path, content: &str) -> Result<()> {
    std::fs::write(path, content)
        .with_context(|| format!("failed to write to the file {}", path.display()))
}

/// Resolves the input paths to the files to format.
///
/// Directories are searched recursively for `.typ` files, skipping hidden
/// entries. Duplicates are removed, and the results are sorted if any
/// directory was expanded.
fn resolve_typst_files(input: &[PathBuf]) -> Vec<PathBuf> {
    fn is_hidden(entry: &DirEntry) -> bool {
        entry
            .file_name()
            .to_str()
            .is_some_and(|s| s.starts_with('.'))
    }

    let mut files = Vec::new();
    let mut has_dir = false;
    for path in input.iter().map(fs::normalize_path).unique() {
        if path.is_dir() {
            has_dir = true;
            let entries = WalkDir::new(path)
                .into_iter()
                .filter_entry(|e| !is_hidden(e))
                .filter_map(Result::ok);
            for entry in entries {
                if entry.file_type().is_file() && entry.path().extension() == Some("typ".as_ref()) {
                    files.push(entry.into_path());
                }
            }
        } else {
            files.push(path.clone());
        }
    }
    if has_dir {
        files.sort_unstable();
    }
    files
}

/// Prints the unified diff of the changes made to the given path.
fn print_unified_diff(original: &str, modified: &str, path: Option<&Path>) {
    print!(
        "{}",
        SourceDiff {
            original,
            modified,
            path,
        }
    );
}
