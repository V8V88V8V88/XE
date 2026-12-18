mod support;
use support::{error_of, output_of};

fn xe_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn check_lines(source: &str, cases: Vec<(String, &str)>) {
    let output = output_of(source);
    let lines: Vec<&str> = output.lines().collect();
    assert_eq!(lines.len(), cases.len(), "output:\n{output}");
    let failures: Vec<String> = cases
        .iter()
        .zip(&lines)
        .filter(|((_, expected), actual)| expected != *actual)
        .map(|((label, expected), actual)| format!("{label}\n  expected {expected}\n  actual   {actual}"))
        .collect();
    assert!(failures.is_empty(), "{} mismatches:\n{}", failures.len(), failures.join("\n"));
}

const FIND_CASES: &[(&str, &str, &str)] = &[
    ("hello world", "o w", "[[\"o w\"]]"),
    ("hello", "xyz", "[]"),
    ("abc", "", "[[\"\"], [\"\"], [\"\"], [\"\"]]"),
    ("a.c abc", "a\\.c", "[[\"a.c\"]]"),
    ("abc\nabc", "a.c", "[[\"abc\"], [\"abc\"]]"),
    ("a\nb", "a.b", "[]"),
    ("a\nb", "(?s)a.b", "[[\"a\\nb\"]]"),
    ("héllo wörld", "h.llo", "[[\"héllo\"]]"),
    ("日本語テキスト", "本.テ", "[[\"本語テ\"]]"),
    ("😀a😀b", ".", "[[\"😀\"], [\"a\"], [\"😀\"], [\"b\"]]"),
    ("tab\there", "\\t", "[[\"\\t\"]]"),
    ("line\u{d}\nnext", "\\r\\n", "[[\"\\r\\n\"]]"),
    ("x\u{c}y\u{b}z", "[\\f\\v]", "[[\"\\u{c}\"], [\"\\u{b}\"]]"),
    ("a\u{1}b", "\\x01", "[[\"\\u{1}\"]]"),
    ("a\u{0}b", "\\0", "[[\"\\0\"]]"),
    ("back\\slash", "\\\\", "[[\"\\\\\"]]"),
    ("1+1=2", "1\\+1", "[[\"1+1\"]]"),
    ("f(x)", "\\(x\\)", "[[\"(x)\"]]"),
    ("[a]", "\\[a\\]", "[[\"[a]\"]]"),
    ("{x}", "\\{x\\}", "[[\"{x}\"]]"),
    ("$5 ^x", "\\$\\d", "[[\"$5\"]]"),
    ("a^b", "\\^", "[[\"^\"]]"),
    ("a|b", "a\\|b", "[[\"a|b\"]]"),
    ("what?", "t\\?", "[[\"t?\"]]"),
    ("a/b", "a\\/b", "[[\"a/b\"]]"),
    ("a-b", "a\\-b", "[[\"a-b\"]]"),
    ("2*3", "2\\*3", "[[\"2*3\"]]"),
    ("AB", "\\x41\\x42", "[[\"AB\"]]"),
    ("café", "caf\\u00e9", "[[\"café\"]]"),
    ("Ωmega", "\\u03a9", "[[\"Ω\"]]"),
    ("ab12 cd_3!", "\\d", "[[\"1\"], [\"2\"], [\"3\"]]"),
    ("ab12 cd_3!", "\\w+", "[[\"ab12\"], [\"cd_3\"]]"),
    ("ab12 cd_3!", "\\s", "[[\" \"]]"),
    ("ab12 cd_3!", "\\D+", "[[\"ab\"], [\" cd_\"], [\"!\"]]"),
    ("ab12 cd_3!", "\\W", "[[\" \"], [\"!\"]]"),
    ("a b\tc\nd", "\\S+", "[[\"a\"], [\"b\"], [\"c\"], [\"d\"]]"),
    ("naïve café", "\\w+", "[[\"naïve\"], [\"café\"]]"),
    ("abcxyz", "[abc]", "[[\"a\"], [\"b\"], [\"c\"]]"),
    ("hello-world_42", "[a-z0-9_]+", "[[\"hello\"], [\"world_42\"]]"),
    ("abc123", "[^a-z]+", "[[\"123\"]]"),
    ("a]b", "[]a]+", "[[\"a]\"]]"),
    ("a]b", "[^]]", "[[\"a\"], [\"b\"]]"),
    ("a-b+c", "[-+]", "[[\"-\"], [\"+\"]]"),
    ("a-b+c", "[+-]", "[[\"-\"], [\"+\"]]"),
    ("a1 b2", "[\\d\\s]+", "[[\"1 \"], [\"2\"]]"),
    ("a.b", "[.]", "[[\".\"]]"),
    ("tab\tx", "[\\t]", "[[\"\\t\"]]"),
    ("x^y", "[\\^]", "[[\"^\"]]"),
    ("x^y", "[x^]+", "[[\"x^\"]]"),
    ("ABCabc", "[A-Ca]+", "[[\"ABCa\"]]"),
    ("a\\b", "[\\\\]", "[[\"\\\\\"]]"),
    ("éèê e", "[à-ÿ]+", "[[\"éèê\"]]"),
    ("a[b", "[[]", "[[\"[\"]]"),
    ("12ab", "[\\w&&]+", "[[\"12ab\"]]"),
    ("a-z", "[a\\-z]+", "[[\"a-z\"]]"),
    ("A1_ !", "[\\W\\d]+", "[[\"1\"], [\" !\"]]"),
    ("A1_ !", "[^\\W]+", "[[\"A1_\"]]"),
    ("AB", "[\\x41-\\x42]+", "[[\"AB\"]]"),
    ("abc", "^a", "[[\"a\"]]"),
    ("abc", "^b", "[]"),
    ("abc", "c$", "[[\"c\"]]"),
    ("abc", "b$", "[]"),
    ("a\nb\nc", "^\\w", "[[\"a\"]]"),
    ("a\nb\nc", "(?m)^\\w", "[[\"a\"], [\"b\"], [\"c\"]]"),
    ("a\nb\nc", "(?m)\\w$", "[[\"a\"], [\"b\"], [\"c\"]]"),
    ("a\nb\n", "(?m)$", "[[\"\"], [\"\"], [\"\"]]"),
    ("a\nb\n", "(?m)^", "[[\"\"], [\"\"], [\"\"]]"),
    ("", "^$", "[[\"\"]]"),
    ("x", "^$", "[]"),
    ("cat concat cat", "\\bcat\\b", "[[\"cat\"], [\"cat\"]]"),
    ("cat concat cat", "\\Bcat", "[[\"cat\"]]"),
    ("one two", "\\b", "[[\"\"], [\"\"], [\"\"], [\"\"]]"),
    ("one two", "\\B", "[[\"\"], [\"\"], [\"\"], [\"\"]]"),
    ("über alles", "\\b\\w+\\b", "[[\"über\"], [\"alles\"]]"),
    ("abc", "a^", "[]"),
    ("abc", "$c", "[]"),
    ("abcd", "(a)(b)(c)", "[[\"abc\", \"a\", \"b\", \"c\"]]"),
    ("abcd", "(?:a)(b)", "[[\"ab\", \"b\"]]"),
    ("abcd", "(a(b(c)))", "[[\"abc\", \"abc\", \"bc\", \"c\"]]"),
    ("cat dog", "cat|dog", "[[\"cat\"], [\"dog\"]]"),
    ("dog cat", "cat|dog", "[[\"dog\"], [\"cat\"]]"),
    ("abc", "a|ab|abc", "[[\"a\"]]"),
    ("abc", "abc|ab|a", "[[\"abc\"]]"),
    ("xyz", "(a)|(y)|(z)", "[[\"y\", none, \"y\", none], [\"z\", none, none, \"z\"]]"),
    ("abab", "(ab)+", "[[\"abab\", \"ab\"]]"),
    ("abcabd", "(ab(c|d))+", "[[\"abcabd\", \"abd\", \"d\"]]"),
    ("ac", "a(b)?c", "[[\"ac\", none]]"),
    ("aXbXc", "(X)?b", "[[\"Xb\", \"X\"]]"),
    ("", "a|", "[[\"\"]]"),
    ("ab", "|a", "[[\"\"], [\"a\"], [\"\"], [\"\"]]"),
    ("abcd", "(a|ab)(c|bcd)(d*)", "[[\"abcd\", \"a\", \"bcd\", \"\"]]"),
    ("aaa", "(a|aa)*", "[[\"aaa\", \"a\"], [\"\", none]]"),
    ("color colour", "colou?r", "[[\"color\"], [\"colour\"]]"),
    ("abba", "(a|b)*", "[[\"abba\", \"a\"], [\"\", none]]"),
    ("ab", "(a)|b", "[[\"a\", \"a\"], [\"b\", none]]"),
    ("aaaa", "a*", "[[\"aaaa\"], [\"\"]]"),
    ("baaa", "a*", "[[\"\"], [\"aaa\"], [\"\"]]"),
    ("aaaa", "a+", "[[\"aaaa\"]]"),
    ("aaaa", "a?", "[[\"a\"], [\"a\"], [\"a\"], [\"a\"], [\"\"]]"),
    ("aaaa", "a{2}", "[[\"aa\"], [\"aa\"]]"),
    ("aaaaa", "a{2,}", "[[\"aaaaa\"]]"),
    ("aaaaa", "a{2,3}", "[[\"aaa\"], [\"aa\"]]"),
    ("aaaaa", "a{0,2}", "[[\"aa\"], [\"aa\"], [\"a\"], [\"\"]]"),
    ("aaaa", "a*?", "[[\"\"], [\"a\"], [\"\"], [\"a\"], [\"\"], [\"a\"], [\"\"], [\"a\"], [\"\"]]"),
    ("aaaa", "a+?", "[[\"a\"], [\"a\"], [\"a\"], [\"a\"]]"),
    ("aaaa", "a??", "[[\"\"], [\"a\"], [\"\"], [\"a\"], [\"\"], [\"a\"], [\"\"], [\"a\"], [\"\"]]"),
    ("aaaaa", "a{2,3}?", "[[\"aa\"], [\"aa\"]]"),
    ("aaaaa", "a{2,}?", "[[\"aa\"], [\"aa\"]]"),
    ("<b>x</b><i>y</i>", "<.+>", "[[\"<b>x</b><i>y</i>\"]]"),
    ("<b>x</b><i>y</i>", "<.+?>", "[[\"<b>\"], [\"</b>\"], [\"<i>\"], [\"</i>\"]]"),
    ("a{1}", "a{", "[[\"a{\"]]"),
    ("x{a}", "x{a}", "[[\"x{a}\"]]"),
    ("a{,2}x", "a{,2}", "[[\"a\"], [\"\"], [\"\"], [\"\"], [\"\"], [\"\"], [\"\"]]"),
    ("ab{2", "b{2", "[[\"b{2\"]]"),
    ("a{1,x}", "a{1,x}", "[[\"a{1,x}\"]]"),
    ("abbb", "ab{0}", "[[\"a\"]]"),
    ("aaa", "(a){2}", "[[\"aa\", \"a\"]]"),
    ("abab", "(?:ab){2}", "[[\"abab\"]]"),
    ("aaaa", "a{1}", "[[\"a\"], [\"a\"], [\"a\"], [\"a\"]]"),
    ("xaaay", "xa{2,5}y", "[[\"xaaay\"]]"),
    ("xay", "xa{2,5}y", "[]"),
    ("aaa", "(a?){3}", "[[\"aaa\", \"a\"], [\"\", \"\"]]"),
    ("aaab", "a*ab", "[[\"aaab\"]]"),
    ("ab", "a*?b", "[[\"ab\"]]"),
    ("aaa", "(a+?)(a*)", "[[\"aaa\", \"a\", \"aa\"]]"),
    ("aaa", "(a*?)(a?)", "[[\"a\", \"\", \"a\"], [\"a\", \"\", \"a\"], [\"a\", \"\", \"a\"], [\"\", \"\", \"\"]]"),
    ("b", "(a*)*", "[[\"\", \"\"], [\"\", \"\"]]"),
    ("b", "(a*)+", "[[\"\", \"\"], [\"\", \"\"]]"),
    ("ab", "(a|b*)*", "[[\"ab\", \"\"], [\"\", \"\"]]"),
    ("ab", "(a?)*?", "[[\"\", none], [\"a\", \"a\"], [\"\", none], [\"\", none]]"),
    ("abc", "(?:)*", "[[\"\"], [\"\"], [\"\"], [\"\"]]"),
    ("aaa", "(a|)+", "[[\"aaa\", \"\"], [\"\", \"\"]]"),
    ("aa", "(a*)*", "[[\"aa\", \"\"], [\"\", \"\"]]"),
    ("aa", "(a*)+", "[[\"aa\", \"\"], [\"\", \"\"]]"),
    ("ab", "(a|b*)*?c|.", "[[\"a\", none], [\"b\", none]]"),
    ("aab", "(a|)*b", "[[\"aab\", \"\"]]"),
    ("ab", "(a|b|)*", "[[\"ab\", \"\"], [\"\", \"\"]]"),
    ("aaa", "(a|){0,3}", "[[\"aaa\", \"a\"], [\"\", \"\"]]"),
    ("aaa", "(a|){2,}", "[[\"aaa\", \"\"], [\"\", \"\"]]"),
    ("aba", "((a)|b)*", "[[\"aba\", \"a\", \"a\"], [\"\", none, none]]"),
    ("abab", "(?:(a)|(b))+", "[[\"abab\", \"a\", \"b\"]]"),
    ("aaa", "(a?)+?a", "[[\"aa\", \"a\"], [\"a\", \"\"]]"),
    ("aaab", "(a*?)*b", "[[\"aaab\", \"\"]]"),
    ("ab", "((a*)*b)*", "[[\"ab\", \"ab\", \"\"], [\"\", none, none]]"),
    ("abc", "x*", "[[\"\"], [\"\"], [\"\"], [\"\"]]"),
    ("abxd", "x*", "[[\"\"], [\"\"], [\"x\"], [\"\"], [\"\"]]"),
    ("aaa", "a*?", "[[\"\"], [\"a\"], [\"\"], [\"a\"], [\"\"], [\"a\"], [\"\"]]"),
    ("abc", "\\b", "[[\"\"], [\"\"]]"),
    ("", "x*", "[[\"\"]]"),
    ("ab", "(|a)+", "[[\"\", \"\"], [\"a\", \"\"], [\"\", \"\"], [\"\", \"\"]]"),
    ("Hello HELLO hello", "(?i)hello", "[[\"Hello\"], [\"HELLO\"], [\"hello\"]]"),
    ("ABC", "(?i)[a-c]+", "[[\"ABC\"]]"),
    ("abc", "(?i)[A-C]+", "[[\"abc\"]]"),
    ("ÉCOLE école", "(?i)école", "[[\"ÉCOLE\"], [\"école\"]]"),
    ("ΣΑΣ σας", "(?i)σας", "[[\"ΣΑΣ\"], [\"σας\"]]"),
    ("A\nB", "(?im)^b", "[[\"B\"]]"),
    ("A\nB", "(?is)a.b", "[[\"A\\nB\"]]"),
    ("x\ny", "(?ms)x.^y", "[[\"x\\ny\"]]"),
    ("ABC", "(?i)[^a]+", "[[\"BC\"]]"),
    ("Straße", "(?i)STRASSE", "[]"),
    ("aBc", "(?i)\\w+", "[[\"aBc\"]]"),
    ("A\nb", "(?i)(?m)^B", "[[\"b\"]]"),
    ("ﬁx 日本 émoji 😀!", "\\w+", "[[\"ﬁx\"], [\"日本\"], [\"émoji\"]]"),
    ("😀😁😂", "😁", "[[\"😁\"]]"),
    ("😀😁😂", "[😀-😁]+", "[[\"😀😁\"]]"),
    ("a😀b", "a.b", "[[\"a😀b\"]]"),
    ("ab", "(?:😀|b)", "[[\"b\"]]"),
    ("𝔘𝔫𝔦", "\\w", "[[\"𝔘\"], [\"𝔫\"], [\"𝔦\"]]"),
];

const REPLACE_CASES: &[(&str, &str, &str, &str)] = &[
    ("hello world", "o", "0", "\"hell0 w0rld\""),
    ("abc", "x*", "-", "\"-a-b-c-\""),
    ("abxd", "x*", "-", "\"-a-b--d-\""),
    ("John Smith", "(\\w+) (\\w+)", "$2, $1", "\"Smith, John\""),
    ("abc", "b", "[$0]", "\"a[b]c\""),
    ("abc", "b", "$$", "\"a$c\""),
    ("abc", "(b)", "${1}1", "\"ab1c\""),
    ("abc", "(b)", "$1$1", "\"abbc\""),
    ("abc", "(x)?b", "<$1>", "\"a<>c\""),
    ("aaa", "a", "", "\"\""),
    ("a.b.c", "\\.", "\\", "\"a\\\\b\\\\c\""),
    ("2024-01-15", "(\\d+)-(\\d+)-(\\d+)", "$3/$2/$1", "\"15/01/2024\""),
    ("abc", "", "-", "\"-a-b-c-\""),
    ("héllo", "l+", "L", "\"héLo\""),
    ("x", "y", "z", "\"x\""),
    ("abcdefghijkl", "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)(k)", "$11$10${1}0", "\"kja0l\""),
    ("a b  c", "\\s+", " ", "\"a b c\""),
    ("AbC", "(?i)[a-c]", "x", "\"xxx\""),
    ("cost 5", "(\\d)", "$$$1", "\"cost $5\""),
    ("aaa", "a*", "x", "\"xx\""),
    ("a\nb", "(?m)^", "> ", "\"> a\\n> b\""),
    ("x y z", "\\s", "_", "\"x_y_z\""),
    ("(a|b*)*", "", "", "\"(a|b*)*\""),
    ("abc", "$", "!", "\"abc!\""),
    ("abc", "^", "!", "\"!abc\""),
];

const SPLIT_CASES: &[(&str, &str, &str)] = &[
    ("a,b,,c", ",", "[\"a\", \"b\", \"\", \"c\"]"),
    ("a, b ,c", "\\s*,\\s*", "[\"a\", \"b\", \"c\"]"),
    ("abc", "x", "[\"abc\"]"),
    ("axbc", "x*", "[\"\", \"a\", \"\", \"b\", \"c\", \"\"]"),
    ("abc", "", "[\"\", \"a\", \"b\", \"c\", \"\"]"),
    ("", ",", "[\"\"]"),
    ("", "x*", "[\"\", \"\"]"),
    ("one  two\tthree\n", "\\s+", "[\"one\", \"two\", \"three\", \"\"]"),
    ("a1b22c333", "\\d+", "[\"a\", \"b\", \"c\", \"\"]"),
    ("a1b", "(\\d)", "[\"a\", \"b\"]"),
    (",a,", ",", "[\"\", \"a\", \"\"]"),
    ("aXbxc", "(?i)x", "[\"a\", \"b\", \"c\"]"),
    ("日本,語", ",", "[\"日本\", \"語\"]"),
    ("abc", "a|c", "[\"\", \"b\", \"\"]"),
];

#[test]
fn find_all_agrees_with_python_on_the_syntax_table() {
    let mut source = String::new();
    let mut cases = Vec::new();
    for (text, pattern, expected) in FIND_CASES {
        source.push_str(&format!("print(regex_find_all({}, {}))\n", xe_string(text), xe_string(pattern)));
        cases.push((format!("regex_find_all({text:?}, {pattern:?})"), *expected));
    }
    check_lines(&source, cases);
}

#[test]
fn replace_agrees_with_python() {
    let mut source = String::new();
    let mut cases = Vec::new();
    for (text, pattern, replacement, expected) in REPLACE_CASES {
        source.push_str(&format!(
            "print([regex_replace({}, {}, {})])\n",
            xe_string(text),
            xe_string(pattern),
            xe_string(replacement)
        ));
        cases.push((format!("regex_replace({text:?}, {pattern:?}, {replacement:?})"), *expected));
    }
    let wrapped: Vec<String> = cases.iter().map(|(_, e)| format!("[{e}]")).collect();
    check_lines(&source, cases.iter().zip(&wrapped).map(|((l, _), w)| (l.clone(), w.as_str())).collect());
}

#[test]
fn split_agrees_with_python() {
    let mut source = String::new();
    let mut cases = Vec::new();
    for (text, pattern, expected) in SPLIT_CASES {
        source.push_str(&format!("print(regex_split({}, {}))\n", xe_string(text), xe_string(pattern)));
        cases.push((format!("regex_split({text:?}, {pattern:?})"), *expected));
    }
    check_lines(&source, cases);
}

#[test]
fn results_have_the_documented_shapes() {
    let source = r#"print(regex_find("no digits", "\\d"))
print(regex_find("a1b22", "\\d+"))
print(regex_find("ac", "a(b)?(c)"))
print(regex_find_all("a1b22", "\\d+"))
print(regex_find_all("a1b22", "(\\d)(\\d)?"))
print(regex_find_all("abc", "\\d"))
print(regex_test("abc", "b"), regex_test("abc", "^b"), regex_test("", ""))
print(regex_split("abc", ","))
print(regex_split("", ","))
print(type(regex_find("a", "a")), type(regex_find_all("a", "b")), type(regex_split("a", "b")))
m = regex_find("key=value", "(\\w+)=(\\w+)")
print(m[0], m[1], m[2], length(m))
for match in regex_find_all("x=1, y=22", "(\\w)=(\\d+)"):
    print(match[1], match[2])
"#;
    assert_eq!(
        output_of(source),
        "none\n[\"1\"]\n[\"ac\", none, \"c\"]\n[[\"1\"], [\"22\"]]\n[[\"1\", \"1\", none], [\"22\", \"2\", \"2\"]]\n[]\ntrue false true\n[\"abc\"]\n[\"\"]\nlist list list\nkey=value key value 3\nx 1\ny 22\n"
    );
}

#[test]
fn builtins_work_with_method_syntax_and_as_values() {
    let source = r##"line = "2024-01-15 error: disk full"
print(line.regex_test("error"))
print(line.regex_find("(\\d+)-(\\d+)-(\\d+)"))
print(line.regex_find_all("\\d+"))
print(line.regex_replace("\\d", "#"))
print("a1b2c".regex_split("\\d"))
f = regex_replace
print(f("aaa", "a", "b"))
tests = [regex_test, regex_find]
print(tests[0]("abc", "c"), tests[1]("abc", "c"))
fun apply(g, text):
    return g(text, "[aeiou]")
print(apply(regex_find_all, "banana"), apply(regex_split, "banana"))
"##;
    assert_eq!(
        output_of(source),
        "true\n[\"2024-01-15\", \"2024\", \"01\", \"15\"]\n[[\"2024\"], [\"01\"], [\"15\"]]\n####-##-## error: disk full\n[\"a\", \"b\", \"c\"]\nbbb\ntrue [\"c\"]\n[[\"a\"], [\"a\"], [\"a\"]] [\"b\", \"n\", \"n\", \"\"]\n"
    );
}

#[test]
fn spec_choices_where_python_differs() {
    let source = r#"print(regex_test("a\n", "a$"), regex_test("a\n", "(?m)a$"), regex_test("a", "a$"))
print(regex_find_all("1٣2", "\\d"))
print(regex_find_all("x{,2}", "x{,2}"))
"#;
    assert_eq!(output_of(source), "false true true\n[[\"1\"], [\"2\"]]\n[[\"x\"], [\"\"], [\"\"], [\"\"], [\"\"], [\"\"]]\n");
}

#[test]
fn unicode_text_is_matched_by_character() {
    let source = r#"print(regex_find_all("日本語 text", "."))
print(regex_replace("naïve café", "\\w+", "<$0>"))
print(regex_split("α,β;γ", "[,;]"))
print(regex_find("😀😁", "(.)(.)"))
print(regex_replace("é", "", "-"))
print(regex_find_all("ÀÉÎ àéî", "(?i)àé"))
"#;
    assert_eq!(
        output_of(source),
        "[[\"日\"], [\"本\"], [\"語\"], [\" \"], [\"t\"], [\"e\"], [\"x\"], [\"t\"]]\n<naïve> <café>\n[\"α\", \"β\", \"γ\"]\n[\"😀😁\", \"😀\", \"😁\"]\n-é-\n[[\"ÀÉ\"], [\"àé\"]]\n"
    );
}

const ERROR_CASES: &[(&str, &str)] = &[
    ("(a", "missing ), unterminated subpattern"),
    ("(?:a", "missing ), unterminated subpattern"),
    ("a)", "unbalanced parenthesis: \")\" has no matching \"(\""),
    ("[a", "unterminated character set: missing ]"),
    ("[]", "unterminated character set: missing ]"),
    ("*a", "nothing to repeat: \"*\" must follow something"),
    ("a|+", "nothing to repeat: \"+\" must follow something"),
    ("(*)", "nothing to repeat: \"*\" must follow something"),
    ("{3}", "nothing to repeat: \"{\" must follow something"),
    ("^*", "nothing to repeat: an anchor cannot be repeated"),
    ("\\b+", "nothing to repeat: an anchor cannot be repeated"),
    ("a**", "multiple repeat: \"*\" follows another quantifier"),
    ("a{2}{3}", "multiple repeat: \"{\" follows another quantifier"),
    ("a*??", "multiple repeat: \"?\" follows another quantifier"),
    ("a++", "possessive quantifiers such as \"*+\" and \"++\" are not supported"),
    ("a{1,2}+", "possessive quantifiers such as \"*+\" and \"++\" are not supported"),
    ("a{5,2}", "the repetition {5,2} has a minimum greater than its maximum"),
    ("a{1001}", "the repetition count in {1001} is above the limit of 1000"),
    ("a{2,5000}", "the repetition count in {2,5000} is above the limit of 1000"),
    ("(?:a{1000}){1000}", "the pattern is too large once its repetitions are expanded"),
    ("(a)\\1", "backreferences like \"\\1\" are not supported"),
    ("(?=a)", "lookahead (?= and (?! is not supported"),
    ("(?!a)", "lookahead (?= and (?! is not supported"),
    ("(?<=a)b", "lookbehind (?<= and (?<! is not supported"),
    ("(?<!a)b", "lookbehind (?<= and (?<! is not supported"),
    ("(?P<year>\\d+)", "named groups are not supported"),
    ("(?<year>\\d+)", "named groups are not supported"),
    ("a(?i)", "inline flags like (?i) are only supported at the very start of the pattern"),
    ("(?i:a)", "scoped inline flags like (?i:...) are not supported"),
    ("(?x)a", "unknown flag \"x\"; the supported flags are i, m and s"),
    ("(?#note)", "unsupported group syntax \"(?#\""),
    ("a\\", "the pattern ends with a lone backslash"),
    ("\\q", "bad escape \"\\q\""),
    ("\\A", "bad escape \"\\A\""),
    ("\\x4", "bad escape \"\\x\": expected 2 hex digits"),
    ("\\u12", "bad escape \"\\u\": expected 4 hex digits"),
    ("\\uD800", "bad escape \"\\u\": D800 is not a valid character"),
    ("\\01", "octal escapes are not supported; use \\xHH"),
    ("[z-a]", "bad character range z-a"),
    ("[\\d-z]", "bad character range: a range cannot start or end with a class such as \\d or \\w"),
    ("[\\B]", "bad escape \"\\B\""),
];

#[test]
fn invalid_patterns_are_catchable_runtime_errors() {
    let mut source = String::from("fun check(p):\n    try:\n        regex_find_all(\"x\", p)\n        print(\"no error\")\n    catch err:\n        print(err)\n");
    let mut cases = Vec::new();
    let mut expected = Vec::new();
    for (pattern, reason) in ERROR_CASES {
        source.push_str(&format!("check({})\n", xe_string(pattern)));
        expected.push(format!("invalid regular expression \"{pattern}\": {reason}"));
    }
    source.push_str("deep = join([\"(\" for i in range(250)], \"\")\ncheck(deep)\n");
    expected.push(format!("invalid regular expression \"{}\": groups are nested more than 200 deep", "(".repeat(250)));
    for (i, (pattern, _)) in ERROR_CASES.iter().enumerate() {
        cases.push((format!("pattern {pattern:?}"), expected[i].as_str()));
    }
    cases.push(("deep nesting".to_string(), expected[ERROR_CASES.len()].as_str()));
    check_lines(&source, cases);
}

#[test]
fn every_builtin_reports_invalid_patterns() {
    let source = r#"for f in [regex_test, regex_find, regex_find_all, regex_split]:
    try:
        f("x", "(")
    catch err:
        print(err)
try:
    regex_replace("x", "[", "y")
catch err:
    print(err)
"#;
    let line = "invalid regular expression \"(\": missing ), unterminated subpattern\n";
    assert_eq!(
        output_of(source),
        format!("{line}{line}{line}{line}invalid regular expression \"[\": unterminated character set: missing ]\n")
    );
    assert!(error_of("print(regex_test(\"abc\", \"a{3,1}\"))\n")
        .contains("invalid regular expression \"a{3,1}\": the repetition {3,1} has a minimum greater than its maximum"));
}

#[test]
fn replacement_references_are_checked() {
    let source = r#"fun check(text, pattern, replacement):
    try:
        print(regex_replace(text, pattern, replacement))
    catch err:
        print(err)
check("abc", "(b)", "$2")
check("abc", "b", "$1")
check("abc", "(a)(b)", "${3}")
check("abc", "b", "cost $")
check("abc", "b", "$x")
check("abc", "b", "${1")
check("abc", "b", "${}")
check("xyz", "b", "$5")
check("abc", "(b)", "[${1}0|$10|$$1]")
"#;
    assert_eq!(
        output_of(source),
        "invalid replacement \"$2\": there is no group 2; the pattern has only 1 group\n\
invalid replacement \"$1\": there is no group 1; the pattern has no groups\n\
invalid replacement \"${3}\": there is no group 3; the pattern has only 2 groups\n\
invalid replacement \"cost $\": \"$\" must be followed by a group number, \"{number}\" or another \"$\"\n\
invalid replacement \"$x\": \"$\" must be followed by a group number, \"{number}\" or another \"$\"\n\
invalid replacement \"${1\": \"${\" must be followed by a group number and \"}\"\n\
invalid replacement \"${}\": \"${\" must be followed by a group number and \"}\"\n\
invalid replacement \"$5\": there is no group 5; the pattern has no groups\n\
invalid replacement \"[${1}0|$10|$$1]\": there is no group 10; the pattern has only 1 group\n"
    );
}

#[test]
fn hostile_patterns_and_long_texts_finish_quickly() {
    let source = r#"fun rep(s, n):
    return join([s for i in range(n)], "")
start = clock()
t = rep("a", 45) + "b"
print(regex_test(t, "(a+)+$"), regex_test(t, "(a|aa)+$"), regex_test(t, "^(a|a?)+$"), regex_test(t, "(a*)*c"))
print(regex_test(rep("a", 30), "(?:a?){30}a{30}"))
big = rep("ab", 500000) + "c"
m = regex_find(big, "((?:a|b)*)c")
print(length(m[0]), length(m[1]))
print(regex_test(big, "^(?:a|b)*$"))
words = rep("hello world 12345 foo-bar ", 40000)
print(length(regex_find_all(words, "\\w+")), length(regex_find_all(words, "\\d+")))
print(length(regex_split(words, "\\s+")), length(regex_replace(words, "o", "00")))
print(length(regex_find_all(words, "(?i)FOO|BAR")), regex_test(words, "zzz"))
print(clock() - start < 10)
"#;
    assert_eq!(output_of(source), "false false false false\ntrue\n1000001 1000000\nfalse\n200000 40000\n160001 1200000\n80000 false\ntrue\n");
}

#[test]
fn a_pattern_used_in_a_loop_is_compiled_once() {
    let source = r#"count = 0
start = clock()
for i in range(20000):
    if regex_test(f"item {i}", "^item (\\d+)$"):
        count = count + 1
print(count, clock() - start < 5)
"#;
    assert_eq!(output_of(source), "20000 true\n");
}

#[test]
fn repeats_of_empty_patterns_do_not_blow_up() {
    let source = r#"print(regex_test("ab", "(?:(?:(?:(?:){1000}){1000}){1000}){1000}"))
print(regex_find_all("ab", "(?:(?:(?:a{0}){1000}){1000}){1000}"))
print(regex_find_all("ab", "(a){0}b|(?:){5}a"))
for p in ["(?:(?:(?:a*)*){1000}){1000}", "(?:(?:(?:a?){1000}){100}){100}"]:
    try:
        regex_test("a", p)
    catch err:
        print(err)
"#;
    assert_eq!(
        output_of(source),
        "true\n[[\"\"], [\"\"], [\"\"]]\n[[\"a\", none], [\"b\", none]]\n\
invalid regular expression \"(?:(?:(?:a*)*){1000}){1000}\": the pattern is too large once its repetitions are expanded\n\
invalid regular expression \"(?:(?:(?:a?){1000}){100}){100}\": the pattern is too large once its repetitions are expanded\n"
    );
}

#[test]
fn test_regex_arguments_in_the_wrong_order() {
    let cases = [
        ("line = \"x 12\"\nprint(regex_find_all(\"\\\\d+\", line))", "regex_find_all() takes the text first and the pattern second"),
        ("p = \"x\"\nprint(regex_replace(\"[a-z]+\", p, \"y\"))", "write regex_replace(text, \"[a-z]+\", replacement)"),
        ("p = \"x\"\nprint(regex_test(\"(?i)a\", p))", "regex_test() takes the text first"),
        ("p = \"error\"\nprint(regex_test(\"error.*\", p))", "put the text in a variable first"),
    ];
    for (source, expected) in cases {
        let err = error_of(source);
        assert!(err.contains(expected), "{source}: {err}");
    }
    let source = "print(regex_find_all(\"a.c\", \"abc\"))\np = \"a+\"\nprint(regex_test(\"(555) 123\", p))\nline = \"x 12 y 345\"\nprint(regex_find_all(line, \"\\\\d+\"), line.regex_find_all(\"[a-z]+\"))";
    assert_eq!(output_of(source), "[]\nfalse\n[[\"12\"], [\"345\"]] [[\"x\"], [\"y\"]]\n");
    assert_eq!(output_of("text = \"error.*\"\np = \"error\"\nprint(regex_test(text, p))\n"), "true\n");
}
