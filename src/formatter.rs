use crate::error::{XeError, XeErrorKind, XeResult};
use crate::lexer::{FStringPart, Lexer, TokenKind};

const INDENT: usize = 4;
const MAX_BLANK_LINES: usize = 2;

#[derive(Clone, Copy, PartialEq)]
enum Line {
    Free,
    Statement(usize),
    Inside,
}

pub fn format_source(source: &str) -> XeResult<String> {
    let line_break = if source.contains("\r\n") { "\r\n" } else { "\n" };
    let source = source.replace("\r\n", "\n").replace('\r', "\n");
    let tokens = Lexer::new(&source).tokenize_with_end_lines()?;
    let lines: Vec<&str> = source.split('\n').collect();
    let count = lines.len();
    let mut kinds = vec![Line::Free; count + 2];
    let mut starts_in_string = vec![false; count + 2];
    let mut ends_in_string = vec![false; count + 2];

    let mut level = 0usize;
    let mut at_line_start = true;
    let mut previous_end: Option<usize> = None;
    for (token, end_line) in &tokens {
        let line = token.span.line;
        match token.kind {
            TokenKind::Indent => level += 1,
            TokenKind::Dedent => level = level.saturating_sub(1),
            TokenKind::Newline => {
                at_line_start = true;
                previous_end = None;
            }
            TokenKind::Eof => break,
            TokenKind::RustCode(_) if previous_end != Some(line) => {
                for inner in line..=*end_line {
                    starts_in_string[inner] = true;
                    ends_in_string[inner] = true;
                }
                previous_end = Some(*end_line);
            }
            _ => {
                if let Some(previous) = previous_end {
                    for kind in kinds.iter_mut().take(line).skip(previous + 1) {
                        *kind = Line::Inside;
                    }
                }
                if at_line_start {
                    kinds[line] = Line::Statement(level);
                    at_line_start = false;
                } else if kinds[line] == Line::Free {
                    kinds[line] = Line::Inside;
                }
                for inner in line..*end_line {
                    ends_in_string[inner] = true;
                    starts_in_string[inner + 1] = true;
                }
                previous_end = Some(*end_line);
            }
        }
    }

    let mut output: Vec<String> = Vec::with_capacity(count);
    let mut widths_by_level: Vec<usize> = Vec::new();
    let mut shift: isize = 0;
    let mut blank_run = 0;
    for (index, text) in lines.iter().enumerate() {
        let number = index + 1;
        if starts_in_string[number] {
            blank_run = 0;
            let kept = if ends_in_string[number] { *text } else { text.trim_end() };
            output.push(kept.to_string());
            continue;
        }
        if text.trim().is_empty() {
            blank_run += 1;
            if !output.is_empty() && blank_run <= MAX_BLANK_LINES {
                output.push(String::new());
            }
            continue;
        }
        blank_run = 0;
        let width = indent_width(text);
        let body = text.trim_start();
        let body = if ends_in_string[number] { body } else { body.trim_end() };
        let new_width = match kinds[number] {
            Line::Statement(level) => {
                widths_by_level.truncate(level);
                widths_by_level.resize(level, 0);
                widths_by_level.push(width);
                shift = (level * INDENT) as isize - width as isize;
                level * INDENT
            }
            Line::Inside => (width as isize + shift).max(0) as usize,
            Line::Free => {
                let level = widths_by_level
                    .iter()
                    .rposition(|known| *known == width)
                    .unwrap_or_else(|| next_statement_level(&kinds, number));
                level * INDENT
            }
        };
        output.push(format!("{}{}", " ".repeat(new_width), body));
    }
    while output.last().is_some_and(String::is_empty) {
        output.pop();
    }
    let mut formatted = output.join("\n");
    if !formatted.is_empty() {
        formatted.push('\n');
    }
    if !same_program(&source, &formatted) {
        return Err(XeError::new(
            XeErrorKind::Syntax("xe fmt could not format this file without changing its meaning".to_string()),
            None,
        ));
    }
    Ok(formatted.replace('\n', line_break))
}

fn indent_width(text: &str) -> usize {
    text.chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .map(|c| if c == '\t' { INDENT } else { 1 })
        .sum()
}

fn next_statement_level(kinds: &[Line], after: usize) -> usize {
    kinds[after..]
        .iter()
        .find_map(|kind| match kind {
            Line::Statement(level) => Some(*level),
            _ => None,
        })
        .unwrap_or(0)
}

fn token_kinds(source: &str) -> Option<Vec<TokenKind>> {
    let tokens = Lexer::new(source).tokenize().ok()?;
    let mut kinds: Vec<TokenKind> = Vec::with_capacity(tokens.len());
    for token in tokens {
        if token.kind == TokenKind::Newline && kinds.last().is_none_or(|last| *last == TokenKind::Newline) {
            continue;
        }
        kinds.push(match token.kind {
            TokenKind::FString(parts) => TokenKind::FString(parts.into_iter().map(without_position).collect()),
            kind => kind,
        });
    }
    let end = kinds.len().saturating_sub(1);
    let tail_start = kinds[..end]
        .iter()
        .rposition(|kind| !matches!(kind, TokenKind::Newline | TokenKind::Dedent))
        .map_or(0, |index| index + 1);
    let tail: Vec<TokenKind> = kinds
        .drain(tail_start..end)
        .filter(|kind| *kind != TokenKind::Newline)
        .collect();
    kinds.splice(tail_start..tail_start, tail);
    Some(kinds)
}

fn without_position(part: FStringPart) -> FStringPart {
    match part {
        FStringPart::Expression { source, spec, .. } => FStringPart::Expression {
            source,
            spec,
            line: 0,
            column: 0,
        },
        literal => literal,
    }
}

fn same_program(original: &str, formatted: &str) -> bool {
    let visible = |text: &str| text.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    visible(original) == visible(formatted)
        && token_kinds(original).is_some_and(|before| Some(before) == token_kinds(formatted))
}

#[cfg(test)]
mod tests {
    use super::format_source;

    fn format(source: &str) -> String {
        format_source(source).unwrap()
    }

    #[test]
    fn reindents_blocks_to_four_spaces() {
        let source = "if true:\n  x = 1\n  if x:\n\tprint(x)\nprint(2)\n";
        assert_eq!(format(source), "if true:\n    x = 1\n    if x:\n        print(x)\nprint(2)\n");
    }

    #[test]
    fn moves_continuation_lines_with_their_statement() {
        let source = "fun f():\n  items = [\n    1,\n    2,\n  ]\n  return items\n";
        assert_eq!(
            format(source),
            "fun f():\n    items = [\n      1,\n      2,\n    ]\n    return items\n"
        );
    }

    #[test]
    fn keeps_multiline_strings_untouched() {
        let source = "fun f():\n  text = \"\"\"\n  keep   \n\n\n\n    this\"\"\"   \n  return text\n";
        assert_eq!(
            format(source),
            "fun f():\n    text = \"\"\"\n  keep   \n\n\n\n    this\"\"\"\n    return text\n"
        );
    }

    #[test]
    fn indents_comments_and_cleans_blank_lines() {
        let source = "\n\nfun f():\n  # inside\n  return 1   \n# top\n\n\n\n\nprint(f())  # call\n\n\n";
        assert_eq!(
            format(source),
            "fun f():\n    # inside\n    return 1\n# top\n\n\nprint(f())  # call\n"
        );
    }

    #[test]
    fn a_comment_before_a_block_takes_the_block_indent() {
        let source = "if true:\n      # first\n      x = 1\n";
        assert_eq!(format(source), "if true:\n    # first\n    x = 1\n");
    }

    #[test]
    fn formatting_twice_changes_nothing() {
        let source = "fun f(a):\n\tif a:\n\t\treturn [a,\n\t\t\ta]\n\treturn f\"{a}  \"\n";
        let once = format(source);
        assert_eq!(format(&once), once);
    }

    #[test]
    fn keeps_windows_line_endings() {
        let tidy = "if true:\r\n    x = 1\r\n";
        assert_eq!(format(tidy), tidy);
        assert_eq!(format("if true:\r\n  x = 1  \r\n\r\n"), tidy);
    }

    #[test]
    fn handles_a_missing_final_newline_and_old_mac_line_endings() {
        assert_eq!(format("x = 1"), "x = 1\n");
        assert_eq!(format("if true:\n  x = 1"), "if true:\n    x = 1\n");
        assert_eq!(format("x = 1\ry = 2\rz = 3\r"), "x = 1\ny = 2\nz = 3\n");
    }

    #[test]
    fn reports_lexer_errors() {
        assert!(format_source("x = \"open\n").is_err());
    }
}
