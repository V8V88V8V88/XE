mod support;
use support::{output_of, run_full};

#[test]
fn write_prints_without_a_newline() {
    assert_eq!(output_of("write(\"a\", 1)\nwrite(\"b\")\nprint(\"\")\n"), "a 1b\n");
}

#[test]
fn eprint_goes_to_standard_error() {
    let outcome = run_full("eprint(\"warn\", [1])\nprint(\"ok\")\n", "", &[]);
    assert_eq!(outcome.stdout, "ok\n");
    assert_eq!(outcome.stderr, "warn [1]\n");
    assert_eq!(outcome.code, 0);
}

#[test]
fn read_line_returns_none_at_end_of_input() {
    let source = "lines = []\nline = read_line()\nwhile line != none:\n    append(lines, line)\n    line = read_line()\nprint(lines)\n";
    assert_eq!(run_full(source, "ab\n\ncd", &[]).stdout, "[\"ab\", \"\", \"cd\"]\n");
}

#[test]
fn read_all_returns_all_input() {
    assert_eq!(run_full("print(length(read_all()))\n", "ab\ncd\n", &[]).stdout, "6\n");
}

#[test]
fn console_builtins_work_as_values() {
    assert_eq!(output_of("f = write\nf(\"x\")\nprint(f(\"y\"))\n"), "xynone\n");
}
