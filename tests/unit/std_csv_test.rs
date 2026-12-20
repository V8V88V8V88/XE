mod support;
use support::{error_of, output_of};

#[test]
fn from_csv_reads_rows_of_text() {
    let source = "rows = from_csv(\"name,age\\nAnn,31\\nBob,40\\n\")\nprint(rows)\nprint(from_csv(\"a,b\"))\n";
    assert_eq!(
        output_of(source),
        "[[\"name\", \"age\"], [\"Ann\", \"31\"], [\"Bob\", \"40\"]]\n[[\"a\", \"b\"]]\n"
    );
}

#[test]
fn from_csv_handles_quotes_and_line_breaks() {
    let source = "text = \"\\\"New York, NY\\\",\\\"say \\\"\\\"hi\\\"\\\"\\\",\\\"two\\nlines\\\"\\r\\nx,\\\"\\\",\\n\\n\\\"\\\"\\n\"\nfor row in from_csv(text):\n    print(row)\n";
    assert_eq!(
        output_of(source),
        "[\"New York, NY\", \"say \\\"hi\\\"\", \"two\\nlines\"]\n[\"x\", \"\", \"\"]\n[\"\"]\n"
    );
}

#[test]
fn from_csv_skips_blank_lines_and_a_byte_order_mark() {
    let source = "print(from_csv(\"\\ufeffa,b\\r\\n\\r\\n\\nc,d\\r\\n\"))\nprint(from_csv(\"\"), from_csv(\"\\n\\n\"))\n";
    assert_eq!(output_of(source), "[[\"a\", \"b\"], [\"c\", \"d\"]]\n[] []\n");
}

#[test]
fn from_csv_with_a_header_gives_maps() {
    let source = "people = from_csv(\"name,age,city\\nAnn,31,Paris\\nCid,22\\n\", true)\nprint(people)\nprint(people[0].name, people[1].city)\nprint(from_csv(\"a,b\\n\", true), from_csv(\"\", true))\n";
    assert_eq!(
        output_of(source),
        "[{\"name\": \"Ann\", \"age\": \"31\", \"city\": \"Paris\"}, {\"name\": \"Cid\", \"age\": \"22\", \"city\": none}]\nAnn none\n[] []\n"
    );
}

#[test]
fn from_csv_reports_broken_input() {
    let cases = [
        ("from_csv(\"a\\n\\\"open,b\\nc\")", "CSV has a quoted field on line 2 that is never closed"),
        ("from_csv(\"\\\"a\\\"b,c\")", "CSV line 1 has text after a closing quote"),
        ("from_csv(\"a,b\\n1,2,3\", true)", "CSV row 2 has 3 fields, but the header has 2"),
        ("from_csv(\"a,a\\n1,2\", true)", "CSV header has the column 'a' twice"),
    ];
    for (code, message) in cases {
        let source = format!("try:\n    {code}\ncatch ValueError as e:\n    print(e)\n");
        assert_eq!(output_of(&source), format!("{message}\n"), "{code}");
    }
}

#[test]
fn to_csv_writes_lists() {
    let source = "write(to_csv([[\"name\", \"note\"], [\"Ann\", \"likes, commas\"], [\"Bob\", \"says \\\"hi\\\"\"], [1, 2.5, true, none, \" pad\"], [\"\"], [\"two\\nlines\"]]))\n";
    assert_eq!(
        output_of(source),
        "name,note\nAnn,\"likes, commas\"\nBob,\"says \"\"hi\"\"\"\n1,2.5,true,,\" pad\"\n\"\"\n\"two\nlines\"\n"
    );
}

#[test]
fn to_csv_writes_maps_with_a_header() {
    let source = "rows = [{\"name\": \"Ann\", \"age\": 31}, {\"age\": 40, \"name\": \"Bob\"}, {\"name\": \"Cid\"}]\nwrite(to_csv(rows))\nprint(to_csv([]) == \"\")\n";
    assert_eq!(output_of(source), "name,age\nAnn,31\nBob,40\nCid,\ntrue\n");
}

#[test]
fn csv_round_trips() {
    let source = "rows = [[\"a,b\", \"\\\"q\\\"\", \"x\\r\\ny\", \"\"], [\"\"], [\" lead\", \"trail \"]]\nprint(from_csv(to_csv(rows)) == rows)\nmaps = [{\"k\": \"1\", \"v\": \"a, b\"}, {\"k\": \"2\", \"v\": \"\"}]\nprint(from_csv(to_csv(maps), true) == maps)\n";
    assert_eq!(output_of(source), "true\ntrue\n");
}

#[test]
fn to_csv_rejects_values_it_cannot_write() {
    let cases = [
        ("to_csv(\"text\")", "TypeError", "to_csv() needs a list of rows, not text"),
        ("to_csv([1])", "TypeError", "to_csv() rows must be lists or maps, not number"),
        ("to_csv([[[1]]])", "TypeError", "cannot write list as a CSV field; use text, a number, a boolean or none"),
        ("to_csv([[1], {\"a\": 1}])", "TypeError", "to_csv() rows must all be lists or all be maps"),
        ("to_csv([{\"a\": 1}, [1]])", "TypeError", "to_csv() rows must all be lists or all be maps"),
        ("to_csv([{\"a\": 1}, {\"b\": 2}])", "ValueError", "to_csv() row 2 has the key 'b', which the first row does not have"),
    ];
    for (code, kind, message) in cases {
        let source = format!("try:\n    {code}\ncatch {kind} as e:\n    print(e)\n");
        assert_eq!(output_of(&source), format!("{message}\n"), "{code}");
    }
}

#[test]
fn csv_errors_stop_the_program() {
    assert!(error_of("from_csv(\"\\\"a\")\n").contains("never closed"));
}

#[test]
fn csv_names_can_still_be_used() {
    assert_eq!(output_of("to_csv = 1\nfrom_csv = 2\nprint(to_csv + from_csv)\n"), "3\n");
}

#[test]
fn to_csv_keeps_a_leading_byte_order_mark_in_data() {
    assert_eq!(
        output_of("print(from_csv(to_csv([[\"\\ufeffx\", \"y\"]])))\nprint(from_csv(to_csv([{\"\\ufeffa\": 1}]), true))\nprint(from_csv(\"\\ufeffa,b\\n1,2\\n\"))\n"),
        "[[\"\\u{feff}x\", \"y\"]]\n[{\"\\u{feff}a\": \"1\"}]\n[[\"a\", \"b\"], [\"1\", \"2\"]]\n"
    );
}

#[test]
fn to_csv_rejects_keys_that_write_the_same_column() {
    let source = "try:\n    to_csv([{1: \"a\", \"1\": \"b\"}])\ncatch ValueError as e:\n    print(e)\nprint(to_csv([{1: \"a\", true: \"b\"}]))\n";
    assert_eq!(
        output_of(source),
        "to_csv() would write the column '1' twice; make the keys of the first row different as text\n1,true\na,b\n\n"
    );
}
