use ruff_python_ast::PythonVersion;
use ruff_python_parser::{Mode, ParseOptions, parse_unchecked};

#[test]
fn specific_diagnostics() {
    for (source, message) in [
        (
            "assert x = 1",
            "cannot assign to name here. Maybe you meant '==' instead of '='?",
        ),
        (
            "assert False, x = 1",
            "cannot assign to name here. Maybe you meant '==' instead of '='?",
        ),
        (
            "assert x := 1",
            "cannot use named expression without parentheses here",
        ),
        (
            "case 1:\n    pass",
            "case statement must be inside match statement",
        ),
        ("case 1:", "expected an indented block"),
        (
            "case 1:\n    raise from None",
            "did you forget an expression between 'raise' and 'from'?",
        ),
        (
            "case {_.x: value}:\n    pass",
            "case statement must be inside match statement",
        ),
        (
            "value = f\"\"\"{\n1\n\"\"\"",
            "f-string: expecting '}' to close '{' on line 1",
        ),
        (
            "value = t\"\"\"{\n1\n\"\"\"",
            "t-string: expecting '}' to close '{' on line 1",
        ),
        (
            "value = f\"\"\"{0:\n{1\n\"\"\"",
            "f-string: expecting '}' to close '{' on line 2",
        ),
    ] {
        let parsed = parse_unchecked(
            source,
            ParseOptions::from(Mode::Module).with_target_version(PythonVersion::PY315),
        );
        assert_eq!(parsed.errors()[0].error.to_string(), message, "{source}");
    }
}

#[test]
fn corrected_locations() {
    let source = "match x:\n    case {**rest, 1: value}: pass";
    let parsed = parse_unchecked(source, Mode::Module.into());
    let error = &parsed.errors()[0];
    assert_eq!(
        error.error.to_string(),
        "double star pattern must be the last (right-most) subpattern in the mapping pattern"
    );
    assert_eq!(&source[error.location], "rest");

    for prefix in ["", "b", "f", "t"] {
        let source = format!("print(\n    {prefix}\"first\"\n    {prefix}\"last\"\n    x=1\n)");
        let parsed = parse_unchecked(
            &source,
            ParseOptions::from(Mode::Module).with_target_version(PythonVersion::PY315),
        );
        let error = &parsed.errors()[0];
        assert_eq!(
            error.error.to_string(),
            "invalid syntax. Perhaps you forgot a comma?"
        );
        assert_eq!(&source[error.location], format!("{prefix}\"last\""));
    }
}

#[test]
fn diagnostic_probes_preserve_valid_syntax() {
    for source in ["assert (x := 1)", "assert True, (message := 2)", "case(1)"] {
        let parsed = parse_unchecked(source, Mode::Module.into());
        assert!(
            parsed.errors().is_empty(),
            "{source}: {:?}",
            parsed.errors()
        );
    }
}

#[test]
fn comprehension_unpacking_operands_do_not_relax_displays() {
    let options = ParseOptions::from(Mode::Module).with_target_version(PythonVersion::PY315);
    for (source, valid) in [
        ("{**x or {} for x in []}", true),
        ("(*x or () for x in [])", true),
        ("{**a if flag else b for a in rows}", true),
        ("(*a if flag else b for a in rows)", true),
        ("{**(x) or {}}", false),
        ("{**(x or {})}", true),
        ("{1: 2, **(x) or {}}", false),
        ("(*(x) or (),)", false),
        ("(*(x or ()),)", true),
    ] {
        let parsed = parse_unchecked(source, options.clone());
        assert_eq!(parsed.has_no_syntax_errors(), valid, "{source}: {parsed:?}");
    }
}

#[test]
fn malformed_defaults_and_fields_keep_their_own_diagnostic() {
    let options = ParseOptions::from(Mode::Module).with_target_version(PythonVersion::PY315);
    for (source, message, start, end) in [
        (
            "def foo(a=1,d=,c):\n    pass\n",
            "expected default value expression",
            13,
            14,
        ),
        (
            "def foo(a=1,b,c=):\n    pass\n",
            "parameter without a default follows parameter with a default",
            12,
            13,
        ),
        (
            "f'{6 0}'",
            "invalid syntax. Perhaps you forgot a comma?",
            3,
            6,
        ),
        (
            "t'{x y}'",
            "invalid syntax. Perhaps you forgot a comma?",
            3,
            6,
        ),
        (
            "[f'{1}' 2]",
            "invalid syntax. Perhaps you forgot a comma?",
            1,
            9,
        ),
    ] {
        let parsed = parse_unchecked(source, options.clone());
        let error = &parsed.errors()[0];
        assert_eq!(error.error.to_string(), message, "{source}");
        assert_eq!(
            (
                error.location.start().to_usize(),
                error.location.end().to_usize()
            ),
            (start, end),
            "{source}"
        );
    }
}

#[test]
fn complex_match_pattern_operands_are_numeric_tokens() {
    for (pattern, expected) in [
        ("-1+2j", None),
        ("+1-2j", None),
        (
            "-1+2",
            Some(("imaginary number required in complex literal", "2")),
        ),
        (
            "-1j+2j",
            Some(("real number required in complex literal", "1j")),
        ),
        (
            "+1j+x",
            Some(("real number required in complex literal", "1j")),
        ),
        ("(1)+2j", Some(("invalid syntax", "+"))),
        ("1+(2j)", Some(("invalid syntax", "("))),
        ("-1 + +2j", Some(("invalid syntax", "+"))),
        ("1+x", Some(("invalid syntax", "x"))),
        (
            "{1+2: value}",
            Some(("imaginary number required in complex literal", "2")),
        ),
        (
            "C(1+2)",
            Some(("imaginary number required in complex literal", "2")),
        ),
    ] {
        let source = format!("match obj:\n    case {pattern}: pass\n");
        let parsed = parse_unchecked(
            &source,
            ParseOptions::from(Mode::Module).with_target_version(PythonVersion::PY315),
        );
        if let Some((message, token)) = expected {
            let error = &parsed.errors()[0];
            assert_eq!(error.error.to_string(), message, "{source}");
            let start = usize::from(error.location.start());
            let end = usize::from(error.location.end());
            assert_eq!(&source[start..end], token, "{source}");
        } else {
            assert!(
                parsed.errors().is_empty(),
                "{source}: {:?}",
                parsed.errors()
            );
        }
    }
}
