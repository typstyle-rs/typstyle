#import "../book.typ": *

#show: book-page.with(title: "Math Equation Formatting")

#show: render-examples

= Flavor Detection

Typstyle uses flavor detection for equations, which is decided on the direct space after the opening `$`.

```typst
$ sin $

$ cos
$

$
tan $
```

You can easily switch equations between inline and block by altering the direct space after the opening `$`.

= Formatting Rules

Typstyle applies specific formatting rules to math equations:

- Spaces are preserved around fractions when they exist
- No padding is added to the last cell in math alignments
- Backslashes are preserved
- Inline equations are never aligned or padded
- Spaces between variables and underscores are preserved: `$ #mysum _(i=0) $`

= Alignment

Typstyle aligns `&` symbols in math equations, even with multiline cells. Non-block equations are never aligned:

```typst
$1/2x + y &= 3 \ y &= 3 - 1/2x$

$
F_n&=sum_(i=1)^n i^2&n > 0 \
a&<b+1&forall b < 1
$

$
a&=cases(
x + y, "if condition A",
z + w, "if condition B"
) \
b&=matrix(
1, 2;
3, 4
) \
c&=sum_(i=1)^n x_i
$
```

Set `math_formatting: "unaligned"` (or pass `--math-formatting=unaligned`) to
format math tokens without the alignment grid.

= Comments in Math

Typstyle can format math equations containing comments while preserving their meaning and proper placement:

```typst
$frac(// numerator
x, /* denominator */ y)$

$mat(1, /* row 1 */ 2; 3, // row 2
4)$

$sum_(i=1 /* start */ )^(n // end
) x_i$
```

= Preserving Equations

Set `math_formatting: "preserve"` (or `--math-formatting=preserve`) to copy every
equation's source text verbatim: token spacing, line breaks, blank lines, trailing
spaces, comments, and embedded code stay as written. The default
`math_formatting: "full"` uses the rules above, while `"unaligned"` formats math
without alignment grids.

An enclosing layout can still move the equation's opening line. The equation's own
text is never reindented, so hand-aligned continuation lines keep their original
columns:

```typst
/// typstyle: math_formatting=preserve
- Result:
    $ aa  = b &wide
      cc  = d
    $
```

Range formatting treats a preserved equation as one indivisible unit: selecting
text inside an equation, or selecting an exact equation, produces no text edit.
Selecting an enclosing construct formats the equation as a whole.

