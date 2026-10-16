#import "./book.typ": *

#show: book-page.with(title: "CLI Usage")

#raw(read("../assets/generated/cli-help.txt"), block: true)

= Basic Usage

```bash
# Format multiple files
typstyle -i chapter1.typ chapter2.typ appendix.typ

# Format entire project
typstyle -i .

# Format with specific configuration
typstyle -l 100 -t 4 --wrap-text -i src/
```

= Arguments

== Input Files

```bash
# Format from stdin (default)
cat file.typ | typstyle

# Format specific files
typstyle file1.typ file2.typ

# Format directories (recursively)
typstyle src/ docs/
```

== File Selection

Directory inputs are discovered recursively. The standard ignore files are
respected by default:

```bash
# Respect `.ignore`, `.gitignore`, and local excludes
typstyle -i .

# Discover ignored files too (hidden entries are still skipped)
typstyle -i . --no-respect-ignore-files

# Same selection in check mode
typstyle --check src/
```

Explicitly named files are always formatted, even when they are ignored, hidden,
or use another extension, and explicitly named directories are entered even when
they are ignored:

```bash
# Explicit file overrides ignores
typstyle -i generated/example.typ
```

Entries whose name starts with a dot are always skipped during discovery, even
when an ignore-file negation would whitelist them. `--no-respect-ignore-files`
turns off ignore-file filtering only: extension filtering, hidden-entry
handling, and symlink traversal are unchanged. Ignore matching follows the
ignore patterns without consulting Git's tracked-file index, so a tracked file
matching an ignore pattern is still skipped. Git-specific rules require a
repository, and global Git excludes are intentionally not read because they are
machine-specific.

Discovery errors, including a dangling escape in an ignore rule, abort the run
with exit code `2` before any file is written; unreadable ignore files leave
their rules unapplied without a diagnostic.

Note that shell-expanded globs become explicit arguments, which override ignore
rules: `typstyle *.typ` and `typstyle '*.typ'` are not interchangeable.

=== Ignore Semantics

File discovery uses `gix-ignore` for gitignore pattern matching with
hierarchical resolution, and deliberately supports a smaller subset than Git:

- `.ignore` files apply without a repository and take precedence over Git
  sources. Ancestor lookup for an input path stops at that path's enclosing
  repository root so machine-local `.ignore` files above it are not read.
  `.ignore` files encountered inside the scanned tree keep applying below them,
  including inside nested repositories.
- `.gitignore` and `.git/info/exclude` apply inside a repository. A `.git`
  entry or a `.jj` directory marks a repository; linked-worktree excludes are
  resolved through the common Git directory. A symlinked `.gitignore` in the
  working tree is not read, matching Git.
- A symlinked input directory is resolved for rule lookup, so it observes the
  target's ancestor rules; reported paths keep the supplied spelling.
- Global Git excludes are not read. `core.excludesFile`, `GIT_CONFIG_GLOBAL`,
  `~/.gitconfig`, the XDG or system Git config, and the default global ignore
  file are ignored, so file selection does not depend on the machine.
- Repository-local Git configuration, includes, `core.ignoreCase`, and Git's
  index are not consulted; matching is case-sensitive.
- `.ignore` and `.gitignore` rules are tracked as separate stacks because they
  have different precedence and repository-boundary behavior.

This is a practical subset for recursive discovery, not exact
`git check-ignore` behavior.

= Main Options

== Format Control

=== In-Place Formatting

```bash
# Modify files directly
typstyle -i file.typ
typstyle --inplace file.typ
```

=== Check Mode

```bash
# Exit with non-zero if formatting needed
typstyle --check src/
```

```bash
# Like --check, but shows unified diff of what formatting changes would be made
typstyle --diff src/
```

=== Math Formatting

The default `full` policy rewrites math tokens and alignment. Use `preserve`
to copy each equation's source text verbatim, including spacing, comments, and
embedded code. An enclosing layout may move the equation's opening line, but
the equation's own lines are never reindented:

```bash
typstyle --math-formatting=preserve --inplace file.typ
```

=== Line Endings

The default `preserve` policy retains consistent LF or CRLF conventions.
Use `lf` or `crlf` to force generated breaks:

```bash
# Force LF, including when checking in CI
typstyle --line-ending=lf file.typ

# Force CRLF
typstyle --line-ending=crlf --inplace file.typ

# Preserve the existing convention (the default)
typstyle --line-ending=preserve --inplace file.typ
```

`preserve` generates CRLF only when the input contains at least one CRLF and no
bare LF or bare CR. Mixed endings, bare CR, and inputs without newlines fall back
to LF. Detection uses the whole original document,
including for range formatting. All policies select generated layout breaks; newlines in strings,
verbatim raw spans, preserved equations, and format-disabled source remain verbatim. Raw-block boundary
breaks follow the layout policy.
Diff control lines retain their normal LF output.
The default `--check` accepts formatted CRLF files; use `--line-ending=lf` to enforce LF.

== Format Configuration

=== Line Width

```bash
# Set maximum line width (default: 80)
typstyle -l 100 file.typ
typstyle --line-width 100 file.typ
```

=== Indentation

```bash
# Set indentation width (default: 2)
typstyle -t 4 file.typ
typstyle --indent-width 4 file.typ
```

=== Text Wrapping

```bash
# Wrap text in markup to fit line width (`--wrap-text` is shorthand)
typstyle --wrap-text file.typ
typstyle --wrap-text=fill file.typ

# Place each sentence on its own line
typstyle --wrap-text=sentence file.typ

# Place each sentence on its own line, and wrap long sentences to the line width
typstyle --wrap-text=fill-sentence file.typ
```

= Line Ranges

Use `--lines FIRST:LAST` to format only the selected lines, using 1-based inclusive line numbers.
Repeat the option to select multiple ranges:

```bash
# Format only lines 3 to 5 and line 10
typstyle --lines=3:5 --lines=10 file.typ

# Line ranges also work when reading from stdin
cat file.typ | typstyle --lines=3:5
```

The output is always the complete document; only the selected ranges are reformatted.
A range may expand to the smallest enclosing syntax node when the selected lines are part of a multi-line expression, so the result stays valid.
The option can be combined with `--check`, `--diff`, and `--inplace`, and accepts stdin or a single input file.

= Debug Options

== AST Output

```bash
# Print the Abstract Syntax Tree
typstyle -a file.typ
typstyle --ast file.typ
```

== Pretty Document Output

```bash
# Print the internal pretty document representation
typstyle -p file.typ
typstyle --pretty-doc file.typ
```

== Timing Information

```bash
# Show elapsed time taken by the formatter
typstyle --timing file.typ
```

= Logging Options

See CLI help.
