use ruff_python_ast::token::TokenKind;
use ruff_python_ast::{Expr, InterpolatedStringElement, IpyEscapeKind, Number, Stmt};
use ruff_text_size::{Ranged, TextRange, TextSize};

use crate::{
    LexicalErrorType, Mode, ParseError, ParseErrorType, ParseOptions, parse, parse_cells_unchecked,
    parse_expression, parse_module, parse_unchecked,
};

#[test]
fn yield_recovery_reports_errors_in_source_order() {
    let source = "def f():\n    yield if flag\n";
    let parsed = parse_unchecked(source, ParseOptions::from(Mode::Module));

    assert!(
        matches!(
            parsed.errors(),
            [
                ParseError {
                    error: ParseErrorType::UnparenthesizedYieldExpression,
                    location: yield_range,
                },
                ParseError {
                    error: ParseErrorType::ExpectedToken {
                        expected: TokenKind::Else,
                        ..
                    },
                    location: else_range,
                },
            ] if yield_range.start() < else_range.start()
        ),
        "{:?}",
        parsed.errors()
    );
}

#[test]
fn grammar_order_keeps_missing_in_ahead_of_target_recovery() {
    let source = "[x for x if y]";
    let options = ParseOptions::from(Mode::Module);
    let in_source_order = parse_unchecked(source, options.clone());
    assert!(matches!(
        &in_source_order.errors()[0].error,
        ParseErrorType::InvalidAssignmentTarget { .. }
    ));

    let options = options.with_preserved_error_order();
    let in_grammar_order = parse_unchecked(source, options.clone());
    assert!(matches!(
        &in_grammar_order.errors()[0].error,
        ParseErrorType::OtherError(message) if message == "'in' expected after for-loop variables"
    ));

    let invalid_target = parse_unchecked("[x for (x + 1) in y]", options);
    assert!(matches!(
        &invalid_target.errors()[0].error,
        ParseErrorType::InvalidAssignmentTarget { .. }
    ));
}

#[test]
fn grammar_order_reports_generator_prefix_before_non_argument_recovery() {
    for suffix in [" $)", " @)", " /)", "\n $)", " $, 0)"] {
        let source = format!("f(x for x in y,{suffix}");
        let parsed = parse_unchecked(
            &source,
            ParseOptions::from(Mode::Module).with_preserved_error_order(),
        );
        let generator_error = ParseError {
            error: ParseErrorType::UnparenthesizedGeneratorExpression,
            location: TextRange::new(TextSize::new(2), TextSize::new(14)),
        };
        assert_eq!(parsed.errors().first(), Some(&generator_error), "{source}");
        assert_eq!(
            parsed
                .errors()
                .iter()
                .filter(|e| **e == generator_error)
                .count(),
            1,
            "{source}",
        );
    }
}

#[test]
fn grammar_order_reports_complete_generator_after_other_arguments() {
    for (source, generator_start) in [
        ("f(0, x for x in y, @)", 5),
        ("f(*a, x for x in y, /)", 6),
        ("f(key=0, x for x in y)", 9),
        ("f(key=0, x for x in y, *$)", 9),
        ("class C(x for x in y, $): pass", 8),
        ("class C(key=0, x for x in y): pass", 15),
        ("f(x for x in y, x for x in y)", 2),
        ("f(0, x for x in y\n  $)", 5),
    ] {
        let parsed = parse_unchecked(
            source,
            ParseOptions::from(Mode::Module).with_preserved_error_order(),
        );
        assert_eq!(
            parsed.errors().first(),
            Some(&ParseError {
                error: ParseErrorType::UnparenthesizedGeneratorExpression,
                location: TextRange::new(
                    TextSize::new(generator_start),
                    TextSize::new(generator_start + 12),
                ),
            }),
            "{source}",
        );
    }
}

#[test]
fn mapping_pattern_accepts_interpolated_string_keys_in_ast() {
    for (key, is_template) in [
        (r#"f"first {value}""#, false),
        (r#"f"first" "second""#, false),
        (r#"t"first {value}""#, true),
        (r#"t"first" t"second""#, true),
    ] {
        let source = format!(
            r#"match subject:
    case {{"plain": a, {key}: b, **rest}}:
        pass
"#
        );
        let suite = parse_module(&source).unwrap().into_suite();
        let [Stmt::Match(statement)] = suite.as_slice() else {
            panic!("expected a single match statement: {source}");
        };
        let ruff_python_ast::Pattern::MatchMapping(mapping) = &statement.cases[0].pattern else {
            panic!("expected a mapping pattern: {source}");
        };
        assert_eq!(mapping.keys.len(), 2);
        assert!(matches!(mapping.keys[0], Expr::StringLiteral(_)));
        assert!(if is_template {
            matches!(mapping.keys[1], Expr::TString(_))
        } else {
            matches!(mapping.keys[1], Expr::FString(_))
        });
        assert_eq!(mapping.patterns.len(), 2);
        assert_eq!(mapping.rest.as_ref().unwrap().as_str(), "rest");
    }
}

#[test]
fn test_modes() {
    let source = "a[0][1][2][3][4]";

    assert!(parse(source, ParseOptions::from(Mode::Expression)).is_ok());
    assert!(parse(source, ParseOptions::from(Mode::Module)).is_ok());
}

#[test]
fn test_expr_mode_invalid_syntax1() {
    let source = "first second";
    let error = parse_expression(source).unwrap_err();

    insta::assert_debug_snapshot!(error);
}

#[test]
fn test_expr_mode_invalid_syntax2() {
    let source = r"first

second
";
    let error = parse_expression(source).unwrap_err();

    insta::assert_debug_snapshot!(error);
}

#[test]
fn test_expr_mode_invalid_syntax3() {
    let source = r"first

second

third
";
    let error = parse_expression(source).unwrap_err();

    insta::assert_debug_snapshot!(error);
}

#[test]
fn test_expr_mode_valid_syntax() {
    let source = "first

";
    let parsed = parse_expression(source).unwrap();

    insta::assert_debug_snapshot!(parsed.expr());
}

#[test]
fn test_unicode_aliases() {
    // https://github.com/RustPython/RustPython/issues/4566
    let source = r#"x = "\N{BACKSPACE}another cool trick""#;
    let suite = parse_module(source).unwrap().into_suite();

    insta::assert_debug_snapshot!(suite);
}

#[test]
fn nfkc_normalizes_names() {
    let parsed = parse_expression("𝒞").unwrap();
    let Expr::Name(name) = parsed.expr() else {
        panic!("expected name expression, got {:?}", parsed.expr());
    };

    assert_eq!(name.id.as_str(), "C");
}

#[test]
fn nfkc_normalizes_dotted_names() {
    let suite = parse_module("import 𝒞.𝒟").unwrap().into_suite();
    let [Stmt::Import(import)] = suite.as_slice() else {
        panic!("expected a single import statement, got {suite:?}");
    };
    let [alias] = import.names.as_slice() else {
        panic!("expected a single import alias, got {:?}", import.names);
    };

    assert_eq!(alias.name.id.as_str(), "C.D");
}

#[test]
fn postfix_operations_clear_parenthesized_flag() {
    let is_parenthesized = |source| {
        let mut parser = super::Parser::new(source, ParseOptions::from(Mode::Expression));
        let parsed = parser.parse_conditional_expression_or_higher();
        parsed.is_parenthesized
    };

    assert!(!is_parenthesized("(x).attr"));
    assert!(!is_parenthesized("(x)[0]"));
    assert!(!is_parenthesized("(x)()"));
}

#[test]
fn number_values() {
    let cases = [
        ("1E400", Number::Float(f64::INFINITY)),
        (
            "1E400J",
            Number::Complex {
                real: 0.0,
                imag: f64::INFINITY,
            },
        ),
        (
            "123_456_789_123_456_789_123_456_789_123_456_789",
            Number::Int("123456789123456789123456789123456789".parse().unwrap()),
        ),
        (
            "000_123_456_789_123_456_789_123_456_789_123_456_789J",
            Number::Complex {
                real: 0.0,
                imag: 1.234_567_891_234_567_8e35,
            },
        ),
    ];

    for (source, expected) in cases {
        let parsed = parse_expression(source).unwrap();
        let Expr::NumberLiteral(number) = parsed.expr() else {
            panic!(
                "expected number expression for {source:?}, got {:?}",
                parsed.expr()
            );
        };

        assert_eq!(number.value, expected, "source: {source:?}");
    }
}

#[test]
fn malformed_radix_literals() {
    for source in ["0x", "0o", "0b", "0x_", "0x__1"] {
        assert!(parse_expression(source).is_err(), "source: {source:?}");
    }
}

#[test]
fn interpolated_string_escaped_brace_values() {
    let cases = [
        (r"f'\{{1}}'", r"\{1}"),
        (r"f'\}}'", r"\}"),
        (r"f'\\{{1}}'", r"\{1}"),
        (r"f'\\\{{1}}'", r"\\{1}"),
        (r"t'\{{1}}'", r"\{1}"),
        (r"t'\}}'", r"\}"),
        (r"t'\\{{1}}'", r"\{1}"),
        (r"t'\\\{{1}}'", r"\\{1}"),
        (r"rf'\{{1}}'", r"\{1}"),
        (r"rt'\{{1}}'", r"\{1}"),
    ];

    for (source, expected) in cases {
        let parsed = parse_expression(source).unwrap();
        let elements = match parsed.expr() {
            Expr::FString(string) => &string.as_single_part_fstring().unwrap().elements,
            Expr::TString(string) => &string.as_single_part_tstring().unwrap().elements,
            expression => panic!("expected interpolated string for {source:?}, got {expression:?}"),
        };
        let [InterpolatedStringElement::Literal(literal)] = &**elements else {
            panic!("expected one literal element for {source:?}");
        };

        assert_eq!(&*literal.value, expected, "source: {source:?}");
    }
}

#[test]
fn ipython_escape_command_values() {
    let cases = [
        ("?foo?", IpyEscapeKind::Help, "foo"),
        ("??   foo?", IpyEscapeKind::Help, "foo"),
        ("??   foo  ?", IpyEscapeKind::Help2, "   foo  ?"),
        ("?foo??", IpyEscapeKind::Help2, "foo"),
        ("%foo?", IpyEscapeKind::Help, "%foo"),
        ("%foo??", IpyEscapeKind::Help2, "%foo"),
        ("%%foo???", IpyEscapeKind::Magic2, "foo???"),
        ("!pwd?", IpyEscapeKind::Shell, "pwd?"),
        ("?? \\\n    foo?", IpyEscapeKind::Help, "foo"),
        ("?? \\\r    foo?", IpyEscapeKind::Help, "foo"),
        ("?? \\\r\n    foo?", IpyEscapeKind::Help, "foo"),
    ];

    for (source, expected_kind, expected_value) in cases {
        let suite = parse(source, ParseOptions::from(Mode::Ipython))
            .unwrap()
            .try_into_module()
            .unwrap()
            .into_suite();
        let [Stmt::IpyEscapeCommand(command)] = suite.as_slice() else {
            panic!("expected one IPython escape command for {source:?}, got {suite:?}");
        };

        assert_eq!(command.kind, expected_kind, "source: {source:?}");
        assert_eq!(&*command.value, expected_value, "source: {source:?}");
    }
}

#[test]
fn ipython_escape_command_expression_values() {
    let cases = [
        ("x = !!foo", IpyEscapeKind::Shell, "!foo"),
        ("x = %%foo", IpyEscapeKind::Magic, "%foo"),
    ];

    for (source, expected_kind, expected_value) in cases {
        let suite = parse(source, ParseOptions::from(Mode::Ipython))
            .unwrap()
            .try_into_module()
            .unwrap()
            .into_suite();
        let [Stmt::Assign(assign)] = suite.as_slice() else {
            panic!("expected one assignment for {source:?}, got {suite:?}");
        };
        let Expr::IpyEscapeCommand(command) = assign.value.as_ref() else {
            panic!(
                "expected an IPython escape command for {source:?}, got {:?}",
                assign.value
            );
        };

        assert_eq!(command.kind, expected_kind, "source: {source:?}");
        assert_eq!(&*command.value, expected_value, "source: {source:?}");
    }
}

#[test]
fn test_ipython_escape_commands() {
    let parsed = parse(
        r"
# Normal Python code
(
    a
    %
    b
)

# Dynamic object info
??a.foo
?a.foo
?a.foo?
??a.foo()??

# Line magic
%timeit a = b
%timeit foo(b) % 3
%alias showPath pwd && ls -a
%timeit a =\
  foo(b); b = 2
%matplotlib --inline
%matplotlib \
    --inline

# System shell access
!pwd && ls -a | sed 's/^/\    /'
!pwd \
  && ls -a | sed 's/^/\\    /'
!!cd /Users/foo/Library/Application\ Support/

# Let's add some Python code to make sure that earlier escapes were handled
# correctly and that we didn't consume any of the following code as a result
# of the escapes.
def foo():
    return (
        a
        !=
        b
    )

# Transforms into `foo(..)`
/foo 1 2
;foo 1 2
,foo 1 2

# Indented escape commands
for a in range(5):
    !ls

p1 = !pwd
p2: str = !pwd
foo = %foo \
    bar
bar = %foo?
baz = !pwd?

% foo
foo = %foo  # comment

# Help end line magics
foo?
foo.bar??
foo.bar.baz?
foo[0]??
foo[0][1]?
foo.bar[0].baz[1]??
foo.bar[0].baz[2].egg??
"
        .trim(),
        ParseOptions::from(Mode::Ipython),
    )
    .unwrap();
    insta::assert_debug_snapshot!(parsed.syntax());
}

#[test]
fn test_fstring_expr_inner_line_continuation_and_t_string() {
    let source = r#"f'{\t"i}'"#;

    let parsed = parse_expression(source);

    let error = parsed.unwrap_err();

    insta::assert_debug_snapshot!(error);
}

#[test]
fn test_fstring_expr_inner_line_continuation_newline_t_string() {
    let source = r#"f'{\
t"i}'"#;

    let parsed = parse_expression(source);

    let error = parsed.unwrap_err();

    insta::assert_debug_snapshot!(error);
}

#[test]
fn test_tstring_fstring_middle() {
    let source = "t'{:{F'{\0}F";
    let parsed = parse_expression(source);

    let error = parsed.unwrap_err();

    insta::assert_debug_snapshot!(error);
}

#[test]
fn test_tstring_fstring_middle_fuzzer() {
    let source = "A1[A\u{c}\0:+,>1t'{:f\0:{f\"f\0:\0{fm\0:{f:\u{10}\0\0\0:bb\0{@f>f\u{1}'\0f";
    let parsed = parse_expression(source);

    let error = parsed.unwrap_err();

    insta::assert_debug_snapshot!(error);
}

#[test]
fn normal_python_unaffected() {
    let src = format!("x = {}1{}", "(".repeat(50), ")".repeat(50));
    parse_module(&src).unwrap();
}

/// The module range of a cell-wise parse matches a whole-source parse, so that offsets in the
/// notebook's trailing newline (for example, past the end of an empty last cell) are inside it.
#[test]
fn cells_module_range_spans_source() {
    // Two cells, `x = 1` and an empty one, each followed by a `\n` separator.
    let source = "x = 1\n\n";
    let ranges = [
        TextRange::new(TextSize::new(0), TextSize::new(5)),
        TextRange::empty(TextSize::new(6)),
    ];

    let parsed = parse_cells_unchecked(source, ranges, &ParseOptions::from(Mode::Ipython));

    assert_eq!(
        parsed.syntax().range(),
        parse_module(source).unwrap().syntax().range()
    );
}

#[cfg(all(
    feature = "stacker",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
mod stack_growth {
    use std::assert_matches;

    use ruff_python_ast::{ModModule, Stmt};

    use crate::{
        LexicalErrorType, Mode, ParseErrorType, ParseOptions, Parsed, parse_module, parse_unchecked,
    };

    // Keep recursive ASTs shallow enough for Windows's 1 MiB test-thread stacks.
    const RECURSIVE_AST_TEST_DEPTH: usize = 1_000;

    /// Parses the module `source`, which nests brackets deeper than allowed, and asserts that this is
    /// its only error.
    fn parse_too_deeply_nested(source: &str) -> Parsed<ModModule> {
        let parsed = parse_unchecked(source, ParseOptions::from(Mode::Module))
            .try_into_module()
            .unwrap();
        assert!(!parsed.errors().is_empty());
        for error in parsed.errors() {
            assert_eq!(
                error.error,
                ParseErrorType::Lexical(LexicalErrorType::TooDeeplyNestedBrackets)
            );
        }
        parsed
    }

    #[test]
    fn nested_parens_grow_stack() {
        let src = format!("{}1{}", "(".repeat(1_000), ")".repeat(1_000));
        stacker::grow(32 * 1024, || parse_too_deeply_nested(&src));
    }

    #[test]
    fn deep_nesting_preserves_surrounding_statements() {
        let src = format!(
            "before = 1\n{}1{}\nafter = 2\n",
            "(".repeat(1_000),
            ")".repeat(1_000),
        );
        let parsed = parse_too_deeply_nested(&src);

        assert_matches!(parsed.suite().first(), Some(Stmt::Assign(_)));
        assert_matches!(parsed.suite().last(), Some(Stmt::Assign(_)));
    }

    #[test]
    fn nested_def_blocks_grow_stack() {
        // Each nested function crosses the suite boundary where the parser rechecks the stack.
        // Indentation stops at 99 levels, so the deeper blocks are reported instead of parsed.
        let depth = RECURSIVE_AST_TEST_DEPTH;
        let mut src = String::new();
        for i in 0..depth {
            src.push_str(&"\t".repeat(i));
            src.push_str("def f():\n");
        }
        src.push_str(&"\t".repeat(depth));
        src.push_str("pass\n");
        let error = parse_module(&src).unwrap_err();
        assert_eq!(
            error.error,
            ParseErrorType::Lexical(LexicalErrorType::TooDeepIndentation)
        );
    }

    #[test]
    fn nested_lists_grow_stack() {
        let src = format!("{}1{}", "[".repeat(1_000), "]".repeat(1_000));
        parse_too_deeply_nested(&src);
    }

    #[test]
    fn nested_calls_grow_stack() {
        let src = format!("x = {}1{}", "f(".repeat(1_000), ")".repeat(1_000));
        parse_too_deeply_nested(&src);
    }

    #[test]
    fn nested_subscripts_grow_stack() {
        let src = format!("x = {}1{}", "a[".repeat(1_000), "]".repeat(1_000));
        parse_too_deeply_nested(&src);
    }

    #[test]
    fn nested_match_patterns_grow_stack() {
        // Deeply parenthesised match patterns — exercises pattern-parsing
        // instrumentation in addition to statement / expression paths.
        let mut src = String::from("match x:\n case ");
        for _ in 0..600 {
            src.push('(');
        }
        src.push('y');
        for _ in 0..600 {
            src.push(')');
        }
        src.push_str(": pass\n");
        parse_too_deeply_nested(&src);
    }

    #[test]
    fn nested_invalid_mapping_pattern_keys_grow_stack() {
        let depth = 512;
        let src = format!(
            "match value:\n    case {}0{}:\n        pass\n",
            "{".repeat(depth),
            ": 0}".repeat(depth)
        );
        let parsed = crate::parse_unchecked(&src, ParseOptions::from(Mode::Module));
        assert!(!parsed.errors().is_empty());
    }

    #[test]
    fn binary_paren_interplay_grows_stack() {
        // `1+(1+(1+(1+...)))` — each level alternates a binary operator and a
        // parenthesised sub-expression, exactly like the pattern described in
        // the tracking issue.
        let depth = RECURSIVE_AST_TEST_DEPTH;
        let mut src = String::new();
        for _ in 0..depth {
            src.push_str("1+(");
        }
        src.push('1');
        for _ in 0..depth {
            src.push(')');
        }
        parse_too_deeply_nested(&src);
    }

    #[test]
    fn right_assoc_pow_chain_grows_stack() {
        // `1**1**1**...**1` — `**` is right-associative, so the right operand
        // is parsed by a recursive `parse_binary_expression_or_higher` call
        // *without* any intervening parentheses or atom nesting. This exercises
        // the binary-expression recursion path directly, unlike the
        // `1+(1+(...))` interplay test which recurses through parenthesised
        // atoms.
        let depth = RECURSIVE_AST_TEST_DEPTH;
        let mut src = String::with_capacity(depth * 3 + 1);
        for _ in 0..depth {
            src.push_str("1**");
        }
        src.push('1');
        parse_module(&src).unwrap();
    }

    #[test]
    fn ternary_else_chain_grows_stack() {
        // `1 if 1 else 1 if 1 else ...` — the `else` operand recurses at the
        // conditional layer (`parse_if_expression` -> `orelse`), which is not
        // covered by the binary-expression guard.
        let depth = RECURSIVE_AST_TEST_DEPTH;
        let mut src = String::with_capacity(depth * 12 + 1);
        for _ in 0..depth {
            src.push_str("1 if 1 else ");
        }
        src.push('1');
        parse_module(&src).unwrap();
    }

    #[test]
    fn nested_lambda_chain_grows_stack() {
        // `lambda: lambda: lambda: ...` — the lambda body recurses at the
        // conditional layer (`parse_lambda_expr` -> body), bypassing the
        // binary-expression guard entirely.
        let depth = RECURSIVE_AST_TEST_DEPTH;
        let mut src = String::from("x = ");
        for _ in 0..depth {
            src.push_str("lambda: ");
        }
        src.push('1');
        parse_module(&src).unwrap();
    }

    #[test]
    fn invalid_async_chain_grows_stack() {
        let source = format!("{}x = 1\n", "async ".repeat(5_000));
        let parsed = crate::parse_unchecked(&source, ParseOptions::from(Mode::Module));
        assert!(!parsed.errors().is_empty());
    }

    #[test]
    fn nested_unary_chains_grow_stack() {
        let depth = 300;
        let source = format!("{}1\n", "-~+".repeat(depth));
        parse_module(&source).unwrap();

        let source = format!("{}True\n", "not ".repeat(depth));
        parse_module(&source).unwrap();
    }
}

fn first_error(source: &str) -> ParseErrorType {
    parse_unchecked(source, ParseOptions::from(Mode::Module)).errors()[0]
        .error
        .clone()
}

#[test]
fn unclosed_bracket_at_end_is_incomplete() {
    assert_eq!(
        first_error("x = [\n1,\n"),
        ParseErrorType::Lexical(LexicalErrorType::UnclosedBracket {
            opening: '[',
            incomplete: true,
        })
    );
}

#[test]
fn unclosed_bracket_in_place_of_earlier_error_is_complete() {
    assert_eq!(
        first_error("x = [\nx for x\nin raise(3)\nof x\n"),
        ParseErrorType::Lexical(LexicalErrorType::UnclosedBracket {
            opening: '[',
            incomplete: false,
        })
    );
}

#[test]
fn unclosed_bracket_after_same_line_error() {
    assert_eq!(first_error("def f(:\n").to_string(), "invalid syntax");
}

#[test]
fn number_literal_errors() {
    for (source, message) in [
        ("0x\n", "invalid hexadecimal literal"),
        ("0o9\n", "invalid digit '9' in octal literal"),
        ("0b1_2\n", "invalid digit '2' in binary literal"),
        ("1_\n", "invalid decimal literal"),
        ("1e+x\n", "invalid decimal literal"),
        ("1abc\n", "invalid decimal literal"),
        ("1jx\n", "invalid imaginary literal"),
        (
            "0012\n",
            "leading zeros in decimal integer literals are not permitted; use an 0o prefix for octal integers",
        ),
    ] {
        assert_eq!(first_error(source).to_string(), message, "{source:?}");
    }
}

#[test]
fn number_literal_before_keyword() {
    assert!(parse_unchecked("1if x else 2\n", ParseOptions::from(Mode::Module)).has_valid_syntax());
}

#[test]
fn incompatible_string_prefixes() {
    assert_eq!(
        first_error("x = bu''\n"),
        ParseErrorType::Lexical(LexicalErrorType::IncompatibleStringPrefixes {
            first: 'u',
            second: 'b',
        })
    );
    assert!(parse_unchecked("ub = 1\n", ParseOptions::from(Mode::Module)).has_valid_syntax());
}

#[test]
fn non_printable_character() {
    assert_eq!(
        first_error("x = \u{a0}\n").to_string(),
        "invalid non-printable character U+00A0"
    );
}

#[test]
fn interactive_start_rule_requires_compound_terminator() {
    for (source, dont_imply_dedent, valid) in [
        ("x = 1; x = 2", false, true),
        ("if 1: pass", false, false),
        ("if 1: pass\n", true, true),
        ("if 1:\n pass", false, true),
        ("if 1:\n pass", true, false),
        ("if 1:\n pass\n", true, true),
        ("if 1:\n if 2:\n  pass", false, true),
        ("if 1:\n pass\nelse: pass", false, false),
        ("if 1: pass\nnext = 1", false, false),
    ] {
        let options = ParseOptions::from(Mode::Single).with_dont_imply_dedent(dont_imply_dedent);
        assert_eq!(parse(source, options).is_ok(), valid, "{source:?}");
    }

    assert!(parse_module("if 1: pass").is_ok());
    assert!(parse_module("if 1: pass\nnext = 1").is_ok());
}
