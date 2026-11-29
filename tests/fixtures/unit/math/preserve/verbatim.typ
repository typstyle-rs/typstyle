/// typstyle: math_formatting=preserve

// Inline equations keep their source text.
Inline $a  +  b = c$ and $x_1  =  y_1$ stay untouched.

// A list moves only the opening line; continuation lines stay verbatim.
- Result:
    $ x  =  a + b &wide
      y  =  c + d
    $

// A code block indents the opening line only.
#{
$ alpha  =  1
  beta   =  2
$
}

// Embedded code, comments, blank lines, and tabs stay verbatim.
- Embedded:
    $ x = #(
        1  +  2
      ) + #[
        note
        $ p  =  q
          r  =  s
        $
      ] // keep comment
    $

- Blank and tab:
    $ a  =  b

    	+ c
    $

// Multiline strings inside an equation stay literal.
#{
$ a + "x
y" $
}
