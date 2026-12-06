# typstyle

A beautiful and reliable code formatter for [Typst](https://typst.app/).

[![crates.io](https://img.shields.io/crates/v/typstyle)](https://crates.io/crates/typstyle)
[![npm wasm](https://img.shields.io/npm/v/@typstyle/typstyle-wasm-bundler)](https://www.npmjs.com/package/@typstyle/typstyle-wasm-bundler)
[![docs](https://img.shields.io/badge/docs-latest-blue)](https://typstyle-rs.github.io/typstyle/)
[![CI](https://github.com/typstyle-rs/typstyle/actions/workflows/ci.yml/badge.svg)](https://github.com/typstyle-rs/typstyle/actions/workflows/ci.yml)
[![License](https://img.shields.io/crates/l/typstyle)](LICENSE)

[![Packaging status](https://repology.org/badge/vertical-allrepos/typstyle.svg)](https://repology.org/project/typstyle/versions)

## Try Online First

Try typstyle instantly in your browser: **[🎮 Playground](https://typstyle-rs.github.io/typstyle/playground)**

The playground runs the latest version of typstyle with live formatting. Perfect for testing formatting behavior before installing locally.

## Installation and Usage

### Use as a CLI

#### Installation

You can install `typstyle` using any of the following methods:

1. Download the binary from the [release page](https://github.com/typstyle-rs/typstyle/releases/).
2. Install it from your package manager: <https://repology.org/project/typstyle/versions>.
   1. Notably, typstyle is available in [Archlinux CN](https://www.archlinuxcn.org/archlinux-cn-repo-and-mirror/) repo.
3. Install using [`cargo-binstall`](https://github.com/cargo-bins/cargo-binstall):

   ```sh
   cargo binstall typstyle
   ```

4. Install it with `cargo`:

   ```sh
   cargo install typstyle --locked
   ```

#### CLI Usage

<!-- The CLI usage below is synced from `typstyle -h` by `just sync-readme-cli-help`. -->
```txt
Beautiful and reliable typst code formatter

Usage: typstyle [OPTIONS] [INPUT]...

Arguments:
  [INPUT]...  List of files or directories to format [default: stdin]

Options:
  -i, --inplace  Format the file in place
      --check    Run in 'check' mode. Exits with 0 if input is formatted correctly. Exits with a non-zero status code if formatting is required
      --diff     Run in 'diff' mode. Shows unified diff of what formatting changes would be made. Exits with 0 if input is formatted correctly. Exits with a non-zero status code if formatting is required
  -h, --help     Print help (see more with '--help')
  -V, --version  Print version

Range Selection:
      --lines <FIRST:LAST>  Format only the given line ranges, using 1-based inclusive line numbers. Repeat the option to select multiple ranges

File Selection:
      --respect-ignore-files     Respect `.ignore`, `.gitignore`, and Git's local excludes during directory discovery (default). Use --no-respect-ignore-files to disable
      --no-respect-ignore-files  Disable ignore-file filtering during directory discovery. Hidden entries are still skipped

Format Configuration:
  -l, --line-width <LINE_WIDTH>
          Maximum width of each line [default: 80] [aliases: -c, --column]
  -t, --indent-width <INDENT_WIDTH>
          Number of spaces per indentation level [default: 2] [alias: --tab-width]
      --line-ending <LINE_ENDING>
          Line-ending policy for formatted source output [default: preserve] [possible values: lf, crlf, preserve]
      --no-reorder-import-items
          Disable alphabetical reordering of import items
      --wrap-text[=<WRAP_TEXT>]
          Text wrapping mode: none (default), fill (wrap to line width), sentence (one per line), or fill-sentence (both) [default: none] [possible values: none, fill, sentence, fill-sentence]
      --math-formatting <MATH_FORMATTING>
          Math formatting policy: full (default) or preserve [default: full] [possible values: full, preserve]

Debug Options:
  -a, --ast         Print the AST of the input file
  -p, --pretty-doc  Print the pretty document
      --timing      Show elapsed time taken by the formatter

Log Levels:
  -v, --verbose  Enable verbose logging
  -q, --quiet    Print diagnostics, but nothing else
```

The selected line-ending policy controls generated layout before the formatted
source is written, printed, checked, or diffed. Diff control lines keep their
normal LF output:

- `lf` always generates LF breaks.
- `crlf` always generates CRLF breaks.
- `preserve` (default) generates CRLF breaks when the input contains at least
  one CRLF and has no bare LF or bare CR. Mixed endings, bare CR, and inputs
  without newlines fall back to LF.

All policies preserve newlines in strings, verbatim raw spans, and format-disabled
source. Raw-block boundary breaks follow the layout policy. Range formatting
detects against the entire original document. To enforce LF in CI, use
`typstyle --check --line-ending=lf` explicitly.

Directory inputs are discovered recursively and honor `.ignore`, `.gitignore`,
and Git's local excludes by default. Global Git excludes are intentionally not
read because they are machine-specific. Ignore matching follows the ignore
patterns without consulting Git's tracked-file index, so a tracked file matching
an ignore pattern is still skipped. Git-specific rules require a repository.
Entries whose name starts with a dot are always skipped, even when an ignore-file
negation would whitelist them. `--no-respect-ignore-files` turns off ignore-file
filtering only: extension filtering, hidden-entry handling, and symlink
traversal are unchanged. Explicitly named files are always formatted, even when
ignored, hidden, or using another extension, and explicitly named directories
are entered even when ignored.

Discovery errors, including a dangling escape in an ignore rule, abort the run
with exit code `2` before any file is written; unreadable ignore files leave
their rules unapplied without a diagnostic.

Note that shell-expanded globs become explicit arguments: the shell turns
`typstyle *.typ` into a list of named files, which override ignore rules,
whereas the quoted `typstyle '*.typ'` reaches typstyle unexpanded. The two
invocations are not interchangeable.

##### Ignore Semantics

File discovery uses [`gix-ignore`](https://docs.rs/gix-ignore) for gitignore
pattern matching with hierarchical resolution, and deliberately supports a
smaller subset than Git:

- `.ignore` files apply without a repository and take precedence over all Git
  sources. Ancestor lookup for an input path stops at that path's enclosing
  repository root so machine-local `.ignore` files above it are not read.
  `.ignore` files encountered inside the scanned tree keep applying below them,
  including inside nested repositories.
- `.gitignore` and `.git/info/exclude` apply inside a repository. A `.git`
  entry (directory or worktree pointer file) or a `.jj` directory marks a
  repository; linked-worktree excludes are resolved through the common Git
  directory. A symlinked `.gitignore` in the working tree is not read, matching
  Git.
- A symlinked input directory is resolved for rule lookup, so it observes the
  target's ancestor rules; reported paths keep the supplied spelling.
- Global Git excludes are not read. `core.excludesFile`, `GIT_CONFIG_GLOBAL`,
  `~/.gitconfig`, the XDG or system Git config, and the default global ignore
  file are ignored, so file selection does not depend on the machine.
- Repository-local Git configuration, `[include]`, `core.ignoreCase`, and Git's
  index are not consulted. Matching is case-sensitive.
- `.ignore` and `.gitignore` rules are tracked as separate stacks because they
  have different precedence and repository-boundary behavior.

This is a practical subset for recursive discovery, not exact
`git check-ignore` parity.

#### Examples

- Format a file in place:

  ```sh
  typstyle -i file.typ
  ```

- Format a file and print the result to stdout:

  ```sh
  typstyle file.typ
  ```

- Format multiple files in place:

  ```sh
  typstyle -i file1.typ file2.typ dir/
  ```

- Format all files in a directory:

  ```sh
  typstyle -i dir
  ```

- Respect ignore files while formatting a whole project (the default):

  ```sh
  typstyle -i .
  ```

- Format files that ignore files exclude as well:

  ```sh
  typstyle -i . --no-respect-ignore-files
  ```

- Format an explicitly named file even when it is ignored:

  ```sh
  typstyle -i generated/example.typ
  ```

- Read from stdin and print the result to stdout:

  ```sh
  cat file.typ | typstyle
  ```

- Write the formatted output to a file:

  ```sh
  cat file.typ | typstyle > file-formatted.typ
  ```

### Use in your editor

Typstyle has been integrated into [tinymist](https://github.com/Myriad-Dreamin/tinymist). You can use it in your editor by installing the tinymist plugin and set `tinymist.formatterMode` to `typstyle`.

### Use in typst.app

Checkout [typstyle-tampermonkey](https://github.com/typstyle-rs/typstyle-tampermonkey), a userscript that integrates typstyle into the [typst.app](https://typst.app/) editor.

### Use as a web app

Try the playground at: <https://typstyle-rs.github.io/typstyle/playground>

The playground integrates the latest version of typstyle. If you encounter formatting issues, please verify them in the playground first before reporting bugs.

### Use as a Library

- **Rust**: <https://crates.io/crates/typstyle-core>
- **WebAssembly**: <https://www.npmjs.com/package/@typstyle/typstyle-wasm-bundler>

### Use as a GitHub Action

The [typstyle-action](https://github.com/typstyle-rs/typstyle-action) maintained by [@grayespinoza](https://github.com/grayespinoza) can install and run typstyle in a GitHub Action.

### Use with [pre-commit](https://github.com/pre-commit/pre-commit)

Add this to your `.pre-commit-config.yaml`:

```yaml
  - repo: https://github.com/typstyle-rs/pre-commit-typstyle
    rev: ''  # The revision or tag you want to use
    hooks:
      - id: typstyle
```

### Use with [Jujutsu](https://github.com/jj-vcs/jj)

Configure typstyle as a [`jj fix`](https://docs.jj-vcs.dev/latest/config/#code-formatting-and-other-file-content-transformations) tool:

```toml
[fix.tools.typstyle]
command = ["typstyle"]
patterns = ["glob:'**/*.typ'"]
# Optional: format only the lines changed by each commit
line-range-args = ["--lines=$first:$last"]
```

`jj fix` passes each file's content on stdin and reads the formatted content from stdout, so use the plain `typstyle` command without `-i` or a path argument. `--lines FIRST:LAST` formats only the selected 1-based, inclusive line ranges and prints the complete file.

## Features & Design

### Design Goals

1. **Opinionated**: We want to have a consistent style across all codebases.
2. **Code only**: We want to format only the code. Contents should be left untouched as much as possible.
3. **Convergence**: Running the formatter twice should not change the code.
4. **Correctness**: The formatter should not change the looking of the rendered output.

### Escape Hatch

If you find typstyle is not working as expected, you can use `// @typstyle off` or `/* @typstyle off */` to disable the formatter on the next node of code.

Typstyle also gives up formatting **part** of the code if it is not able to format it correctly. Specifically, it will print that part as is if:

- contains syntax error
- contains syntaxes that are not supported by the formatter

And please let us know the issue by creating an issue on the [GitHub repository](https://github.com/typstyle-rs/typstyle)

### Whitespace Preservation

Typstyle preserves trailing spaces and whitespace-only lines inside multiline strings, raw blocks, and format-disabled source. These spaces can affect content, so the formatter does not trim every output line. Generated indentation and flow spacing avoid adding trailing padding to blank lines or line boundaries. Comments are normalized by their own formatting rules.

Whole-document formatting supplies the final newline through the document layout. Partial formatting follows the selected node's layout rather than appending a newline to every formatted fragment.

### Testing

We maintain a comprehensive suite of tests to ensure the correctness and reliability of typstyle.

1. **Convergence tests**: Format result must be the same when applied twice.
2. **Snapshot tests**: Format result are stored in the `snapshots` directory and are compared to the current result when running the tests.
3. **Correctness test**: We compare the rendered output of the code before and after formatting and ensure they are the same.
4. **E2E Correctness test**: We collect a bunch of typst code repo including `tablex`, `cetz`, `fletcher`... and format them to ensure: (a) the format result converges, and (b) the rendered output is the same.
5. **Typst docs E2E test**: We format every `.typ` file in the official Typst documentation at a pinned revision, checking that each file and its formatted output parse and that formatting converges under the default and reflow configurations.
6. **CLI tests**: We ensure that the CLI arguments can correctly control the behavior of the program, and the output is desirable.

### Benchmark

We provide benchmarks for node attribute computation and pretty printing, including the whole official Typst documentation corpus. Typically, it can format a large document (given parsed source) within 5ms (e.g., `tablex.typ` with ~3000 lines).

The Typst docs corpus is a sparse checkout of the Typst repository at a pinned revision, fetched on first use and cached under `tests/.cache/docs`.

We also have continuous benchmarking for each commit on `master` branch. See <https://typstyle-rs.github.io/typstyle-bench-results/dev/bench/>.

## Why Another Formatter?

Why there is a need for another formatter? We already have [typstfmt](https://github.com/astrale-sharp/typstfmt), [typstfmt](https://github.com/jeffa5/typstfmt), [prettypst](https://github.com/antonWetzel/prettypst). Why another one?

Typstyle started because I had a bunch of ideas on how to improve typst source code formatting but kept finding typstfmt wasn't a good codebase to explore them with. Namely:

- I wanted to use Wadler's pretty printer (implemented by [pretty.rs](https://github.com/Marwes/pretty.rs)) to get consistent and beautiful output for any width. (Note that it is the same technique used in the prettier formatter)
- I didn't have much energy to maintain a bunch combination of configuration options. It turns out to be very hard to make everything correct. So I decided to make it opinionated.
- I wanted to experiment with more testing techniques and make sure the formatter is correct.

So I decided to write something from scratch. I started it about half a year ago and kept working on it in my spare time. Currently it lacks some advanced features but it is already usable for most of the cases. I hope you like it!

## Documentation

See <https://typstyle-rs.github.io/typstyle/>.

## Roadmap

See the [tracking issue](https://github.com/typstyle-rs/typstyle/issues/214).

## Known Issues

You tell us! Bad formatting? Incorrect output? Please create an issue on the [GitHub repository](https://github.com/typstyle-rs/typstyle)!

We've set up comprehensive test suites to ensure the correctness of the formatter. If you find any issues, please let us know! And we can add more tests to prevent the issue from happening again.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for details.
