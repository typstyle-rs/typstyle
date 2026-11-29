//! Tests for math formatting policies: `Preserve` keeps equation source exact;
//! `Unaligned` formats math without `&` alignment grids.

use std::ops::Range;

use typst_syntax::Source;
use typstyle_core::{
    Config, Error, LineEnding, MathFormatting, Typstyle, WrapMode, partial::RangeResult,
};

fn format_default(input: &str) -> String {
    Typstyle::default().format_text(input).render().unwrap()
}

fn formatter() -> Typstyle {
    Typstyle::new(Config::new().with_math_formatting(MathFormatting::Preserve))
}

fn format_preserve(input: &str) -> String {
    formatter().format_text(input).render().unwrap()
}

fn find_range(input: &str, selected: &str) -> Range<usize> {
    let start = input.find(selected).unwrap();
    start..start + selected.len()
}

fn apply_edit(input: &str, edit: RangeResult) -> String {
    let mut output = input.to_owned();
    output.replace_range(edit.source_range, &edit.content);
    output
}

#[test]
fn default_formatting_rewrites_the_reported_equation() {
    let input = "- Result:\n    $ aa  = b &wide\n      cc  = d\n    $\n";
    assert_eq!(
        format_default(input),
        "- Result:\n  $\n    aa = b & wide\n             cc = d\n  $\n"
    );
}

#[test]
fn preserve_copies_the_equation_text_without_indenting_continuations() {
    let input = "- Result:\n    $ aa  = b &wide\n      cc  = d\n    $\n";
    let expected = "- Result:\n  $ aa  = b &wide\n      cc  = d\n    $\n";
    assert_eq!(format_preserve(input), expected);
    assert_eq!(format_preserve(expected), expected);
}

#[test]
fn preserve_does_not_indent_equation_lines_inside_a_code_block() {
    let input = "#{\n$ aa  = b\n  cc  = d\n$\n}\n";
    let expected = "#{\n  $ aa  = b\n  cc  = d\n$\n}\n";
    assert_eq!(format_preserve(input), expected);
    assert_eq!(format_preserve(expected), expected);
}

#[test]
fn preserve_keeps_inline_equations_verbatim() {
    let input = "#let x = 1\nText $a  +  b$ more\n";
    assert_eq!(format_preserve(input), input);
}

#[test]
fn preserve_keeps_embedded_code_content_and_comments_verbatim() {
    let input = "- Result:\n    $ x = #(\n        1  +  2\n      ) + #[\n        note\n      ] // c\n    $\n";
    let expected =
        "- Result:\n  $ x = #(\n        1  +  2\n      ) + #[\n        note\n      ] // c\n    $\n";
    assert_eq!(format_preserve(input), expected);
    assert_eq!(format_preserve(expected), expected);
}

#[test]
fn preserve_keeps_tabs_blank_lines_and_multiline_literals_verbatim() {
    for input in [
        "- Result:\n    $ aa\n    \tcc\n    $\n",
        "- Result:\n    $ aa\n\n        \n      cc\n    $\n",
        "- Result:\n    $ aa + \"x\ny\"\n    $\n",
        "- Result:\n    $ aa + #[```\ncode\n```]\n    $\n",
        "- Result:\n    $ aa /*\ncomment\n*/\n    $\n",
    ] {
        let equation = &input[input.find('$').unwrap()..];
        let output = format_preserve(input);
        assert!(
            output.contains(equation),
            "equation changed: input={input:?}\noutput={output:?}"
        );
        assert_eq!(format_preserve(&output), output, "input={input:?}");
    }
}

#[test]
fn preserve_keeps_equation_line_endings() {
    let crlf_formatter = Typstyle::new(
        Config::new()
            .with_math_formatting(MathFormatting::Preserve)
            .with_line_ending(LineEnding::Crlf),
    );
    assert_eq!(
        crlf_formatter
            .format_text("- Result:\r\n    $ aa\n      cc\n    $\r\n")
            .render()
            .unwrap(),
        "- Result:\r\n  $ aa\n      cc\n    $\r\n"
    );

    let lf_eq = "- Result:\n    $ aa\r\n      cc\r\n    $\n";
    assert_eq!(
        Typstyle::new(
            Config::new()
                .with_math_formatting(MathFormatting::Preserve)
                .with_line_ending(LineEnding::Lf),
        )
        .format_text(lf_eq)
        .render()
        .unwrap(),
        "- Result:\n  $ aa\r\n      cc\r\n    $\n"
    );
}

#[test]
fn preserve_keeps_a_disabled_descendant_verbatim() {
    let input = "- Result:\n    $ aa\n      // @typstyle off\n      + bb\n    $\n";
    let expected = "- Result:\n  $ aa\n      // @typstyle off\n      + bb\n    $\n";
    assert_eq!(format_preserve(input), expected);
    assert_eq!(format_preserve(expected), expected);
}

#[test]
fn preserve_is_idempotent_and_converges_with_wrap_modes() {
    let inputs = [
        "- Result: $ aa  = b\n    cc  = d\n  $\n",
        "First sentence. Second sentence.\n\n- Result:\n    $ aa  = b &wide\n      cc  = d\n    $\n",
        "#{\n$ a  =  b\n  c  =  d\n$\n}\n",
    ];
    for mode in [
        WrapMode::None,
        WrapMode::Fill,
        WrapMode::Sentence,
        WrapMode::FillSentence,
    ] {
        let wrapped = Typstyle::new(
            Config::new()
                .with_width(40)
                .with_wrap_mode(mode)
                .with_math_formatting(MathFormatting::Preserve),
        );
        for input in inputs {
            let first = wrapped.format_text(input).render().unwrap();
            let second = wrapped.format_text(&first).render().unwrap();
            assert_eq!(second, first, "mode={mode:?}, input={input:?}");
            assert_eq!(
                wrapped.format_text(&second).render().unwrap(),
                second,
                "mode={mode:?}, input={input:?}"
            );
        }
    }
}

#[test]
fn unaligned_formatting_skips_the_alignment_grid() {
    let input = "$ a&=b \\\nc&=dd $\n";
    let aligned = Typstyle::new(Config::new())
        .format_text(input)
        .render()
        .unwrap();
    assert_eq!(aligned, "$\n  a & =b \\\n  c & =dd\n$\n");

    let unaligned = Typstyle::new(Config::new().with_math_formatting(MathFormatting::Unaligned))
        .format_text(input)
        .render()
        .unwrap();
    assert_eq!(unaligned, "$\n  a&=b \\\n  c&=dd\n$\n");
}

#[test]
fn selection_inside_an_equation_produces_no_edit() {
    let input = "- Result:\n    $ aa  +  #(1  +  2)\n    $\n";
    for selected in ["aa  +", "1  +  2"] {
        let range = find_range(input, selected);
        let edit = formatter()
            .format_source_range(Source::detached(input), range)
            .unwrap();
        assert!(edit.content.is_empty());
        assert_eq!(apply_edit(input, edit), input);
    }
}

#[test]
fn selection_crossing_an_equation_keeps_it_verbatim() {
    let input = "#{\nlet a=1\n$ aa  = b\n  cc  = d\n$\n}\n";
    let range = find_range(input, "let a=1\n$ aa  = b\n  cc  = d\n$");
    let edit = formatter()
        .format_source_range(Source::detached(input), range)
        .unwrap();
    let output = apply_edit(input, edit);
    assert_eq!(output, "#{\nlet a = 1\n$ aa  = b\n  cc  = d\n$\n}\n");
}

#[test]
fn exact_equation_and_nested_equation_selections_produce_no_edit() {
    let indented = "- Result:\n    $ aa  = b\n      cc  = d\n    $\n";
    let eq_range = find_range(indented, "$ aa  = b\n      cc  = d\n    $");
    let edit = formatter()
        .format_source_range(Source::detached(indented), eq_range.clone())
        .unwrap();
    assert!(edit.source_range.is_empty());
    assert!(edit.content.is_empty());

    let top_ir = formatter()
        .format_source_range_ir(Source::detached(indented), eq_range)
        .unwrap();
    assert!(!top_ir.source_range.is_empty());
    assert!(!top_ir.content.is_empty());

    let nested = "$ a + #[ $ b  +  c $ ] $\n";
    let inner_range = find_range(nested, "$ b  +  c $");
    let text_edit = formatter()
        .format_source_range(Source::detached(nested), inner_range.clone())
        .unwrap();
    assert!(text_edit.source_range.is_empty());
    assert!(text_edit.content.is_empty());

    let ir_edit = formatter()
        .format_source_range_ir(Source::detached(nested), inner_range)
        .unwrap();
    assert!(ir_edit.source_range.is_empty());
    assert!(ir_edit.content.is_empty());
}

#[test]
fn exact_equation_in_single_child_wrapper_produces_no_text_edit() {
    for (input, selected) in [
        (
            "- $ aa  = b\n    cc  = d\n  $\n",
            "$ aa  = b\n    cc  = d\n  $",
        ),
        (
            "-\n  $ aa  = b\n    cc  = d\n  $\n",
            "  $ aa  = b\n    cc  = d\n  $\n",
        ),
        ("#[$ aa  +  bb $]\n", "$ aa  +  bb $"),
        ("#{$ aa  +  bb $}\n", "$ aa  +  bb $"),
        ("= $ aa  +  bb $\n", "$ aa  +  bb $"),
    ] {
        let range = find_range(input, selected);
        let edit = formatter()
            .format_source_range(Source::detached(input), range.clone())
            .unwrap();
        assert!(edit.source_range.is_empty(), "input={input:?}");
        assert!(edit.content.is_empty(), "input={input:?}");

        let ir = formatter()
            .format_source_range_ir(Source::detached(input), range)
            .unwrap();
        assert!(!ir.source_range.is_empty(), "input={input:?}");
        assert!(!ir.content.is_empty(), "input={input:?}");
    }
}

#[test]
fn whole_document_single_equation_range_still_adds_trailing_newline() {
    let input = "$ aa  = b\n  cc  = d\n$";
    let edit = formatter()
        .format_source_range(Source::detached(input), 0..input.len())
        .unwrap();
    assert_eq!(apply_edit(input, edit), format_preserve(input));
}

#[test]
fn preserve_does_not_change_non_math_wrapping_in_indented_partial_ranges() {
    let input = "#{\n  let x = foo(aaaa, bbbb, cccc)\n}\n";
    let range = find_range(input, "let x = foo(aaaa, bbbb, cccc)");
    let full = Typstyle::new(Config::new().with_width(30))
        .format_source_range(Source::detached(input), range.clone())
        .unwrap();
    let preserve = Typstyle::new(
        Config::new()
            .with_width(30)
            .with_math_formatting(MathFormatting::Preserve),
    )
    .format_source_range(Source::detached(input), range)
    .unwrap();
    assert_eq!(preserve.source_range, full.source_range);
    assert_eq!(preserve.content, full.content);
}

#[test]
fn selection_inside_broken_equation_reports_syntax_error() {
    let input = "$ aa + #(1 +) $\n";
    let range = find_range(input, "1 +");
    let err = formatter()
        .format_source_range(Source::detached(input), range)
        .unwrap_err();
    assert!(matches!(err, Error::SyntaxError));
}
