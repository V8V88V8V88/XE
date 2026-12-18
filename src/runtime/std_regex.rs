// XE runtime module: regex. Added to a program only when it uses one of these builtins.

const XE_REGEX_MAX_REPEAT: u64 = 1000;
const XE_REGEX_MAX_DEPTH: usize = 200;
const XE_REGEX_MAX_PROGRAM: usize = 100_000;
const XE_REGEX_MAX_SLOTS: usize = 10_000;
const XE_REGEX_UNSET: usize = usize::MAX;

#[derive(Clone, Copy, PartialEq)]
enum XeRegexAssert {
    TextStart,
    TextEnd,
    LineStart,
    LineEnd,
    WordBoundary,
    NotWordBoundary,
}

#[derive(Clone, Copy)]
enum XeRegexClassItem {
    Range(char, char),
    Digit(bool),
    Word(bool),
    Space(bool),
}

#[derive(Clone)]
struct XeRegexClass {
    negated: bool,
    items: Vec<XeRegexClassItem>,
}

#[derive(Clone)]
enum XeRegexNode {
    Empty,
    Literal(char),
    Any,
    Class(Rc<XeRegexClass>),
    Assert(XeRegexAssert),
    Group(Box<XeRegexNode>, Option<usize>),
    Concat(Vec<XeRegexNode>),
    Alternate(Vec<XeRegexNode>),
    Repeat {
        node: Box<XeRegexNode>,
        min: u32,
        max: Option<u32>,
        greedy: bool,
    },
}

enum XeRegexEscape {
    Char(char),
    Item(XeRegexClassItem),
    Assert(XeRegexAssert),
}

enum XeRegexInst {
    Char(char),
    CharFold(char),
    Any,
    AnyNoNewline,
    Class(Rc<XeRegexClass>),
    Assert(XeRegexAssert),
    Split(usize, usize),
    Jump(usize),
    Save(usize),
    IfEmpty(usize, usize, usize),
    Match,
}

fn xe_regex_is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn xe_regex_lower(c: char) -> char {
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(l), None) => l,
        _ => c,
    }
}

fn xe_regex_fold(c: char) -> char {
    xe_regex_lower(xe_regex_upper(c))
}

fn xe_regex_upper(c: char) -> char {
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(u), None) => u,
        _ => c,
    }
}

impl XeRegexClassItem {
    fn contains(&self, c: char) -> bool {
        match *self {
            XeRegexClassItem::Range(lo, hi) => lo <= c && c <= hi,
            XeRegexClassItem::Digit(negated) => c.is_ascii_digit() != negated,
            XeRegexClassItem::Word(negated) => xe_regex_is_word(c) != negated,
            XeRegexClassItem::Space(negated) => c.is_whitespace() != negated,
        }
    }
}

impl XeRegexClass {
    fn contains(&self, c: char) -> bool {
        self.items.iter().any(|item| item.contains(c))
    }

    fn matches(&self, c: char, ignore_case: bool) -> bool {
        let found = self.contains(c)
            || (ignore_case && (self.contains(xe_regex_lower(c)) || self.contains(xe_regex_upper(c)) || self.contains(xe_regex_fold(c))));
        found != self.negated
    }
}

struct XeRegexParser {
    chars: Vec<char>,
    pos: usize,
    groups: usize,
    ignore_case: bool,
    multi_line: bool,
    dot_all: bool,
}

impl XeRegexParser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.chars.get(self.pos + offset).copied()
    }

    fn parse_flags(&mut self) -> Result<(), String> {
        while self.peek() == Some('(') && self.peek_at(1) == Some('?') {
            let mut end = self.pos + 2;
            while end < self.chars.len() && self.chars[end].is_ascii_alphabetic() {
                end += 1;
            }
            if end == self.pos + 2 || self.chars.get(end) != Some(&')') {
                return Ok(());
            }
            for &flag in &self.chars[self.pos + 2..end] {
                match flag {
                    'i' => self.ignore_case = true,
                    'm' => self.multi_line = true,
                    's' => self.dot_all = true,
                    other => return Err(format!("unknown flag \"{}\"; the supported flags are i, m and s", other)),
                }
            }
            self.pos = end + 1;
        }
        Ok(())
    }

    fn parse_alternation(&mut self, depth: usize) -> Result<XeRegexNode, String> {
        if depth > XE_REGEX_MAX_DEPTH {
            return Err(format!("groups are nested more than {} deep", XE_REGEX_MAX_DEPTH));
        }
        let mut branches = vec![self.parse_concat(depth)?];
        while self.peek() == Some('|') {
            self.pos += 1;
            branches.push(self.parse_concat(depth)?);
        }
        Ok(if branches.len() == 1 {
            branches.pop().unwrap_or(XeRegexNode::Empty)
        } else {
            XeRegexNode::Alternate(branches)
        })
    }

    fn parse_concat(&mut self, depth: usize) -> Result<XeRegexNode, String> {
        let mut items = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            let atom = self.parse_atom(depth)?;
            let atom = self.parse_quantifier(atom)?;
            items.push(atom);
        }
        Ok(match items.len() {
            0 => XeRegexNode::Empty,
            1 => items.pop().unwrap_or(XeRegexNode::Empty),
            _ => XeRegexNode::Concat(items),
        })
    }

    fn parse_braces(&self) -> Option<(u64, Option<u64>, usize)> {
        let mut i = self.pos + 1;
        let number = |i: &mut usize| -> Option<u64> {
            let start = *i;
            let mut value: u64 = 0;
            while *i < self.chars.len() && self.chars[*i].is_ascii_digit() {
                value = value.saturating_mul(10).saturating_add(self.chars[*i] as u64 - '0' as u64);
                *i += 1;
            }
            if *i == start { None } else { Some(value) }
        };
        let min = number(&mut i);
        match self.chars.get(i) {
            Some('}') => {
                let min = min?;
                Some((min, Some(min), i + 1))
            }
            Some(',') => {
                i += 1;
                let max = number(&mut i);
                if self.chars.get(i) != Some(&'}') {
                    return None;
                }
                Some((min.unwrap_or(0), max, i + 1))
            }
            _ => None,
        }
    }

    fn quantifier_here(&self) -> bool {
        match self.peek() {
            Some('*') | Some('+') | Some('?') => true,
            Some('{') => self.parse_braces().is_some(),
            _ => false,
        }
    }

    fn parse_quantifier(&mut self, atom: XeRegexNode) -> Result<XeRegexNode, String> {
        let (min, max) = match self.peek() {
            Some('*') => {
                self.pos += 1;
                (0, None)
            }
            Some('+') => {
                self.pos += 1;
                (1, None)
            }
            Some('?') => {
                self.pos += 1;
                (0, Some(1))
            }
            Some('{') => match self.parse_braces() {
                Some((min, max, end)) => {
                    let text: String = self.chars[self.pos..end].iter().collect();
                    if min > XE_REGEX_MAX_REPEAT || max.is_some_and(|m| m > XE_REGEX_MAX_REPEAT) {
                        return Err(format!("the repetition count in {} is above the limit of {}", text, XE_REGEX_MAX_REPEAT));
                    }
                    if max.is_some_and(|m| m < min) {
                        return Err(format!("the repetition {} has a minimum greater than its maximum", text));
                    }
                    self.pos = end;
                    (min as u32, max.map(|m| m as u32))
                }
                None => return Ok(atom),
            },
            _ => return Ok(atom),
        };
        if matches!(atom, XeRegexNode::Assert(_)) {
            return Err("nothing to repeat: an anchor cannot be repeated".to_string());
        }
        let mut greedy = true;
        if self.peek() == Some('?') {
            self.pos += 1;
            greedy = false;
        } else if self.peek() == Some('+') {
            return Err("possessive quantifiers such as \"*+\" and \"++\" are not supported".to_string());
        }
        if self.quantifier_here() {
            return Err(format!("multiple repeat: \"{}\" follows another quantifier", self.peek().unwrap_or(' ')));
        }
        Ok(XeRegexNode::Repeat {
            node: Box::new(atom),
            min,
            max,
            greedy,
        })
    }

    fn parse_atom(&mut self, depth: usize) -> Result<XeRegexNode, String> {
        let c = match self.peek() {
            Some(c) => c,
            None => return Ok(XeRegexNode::Empty),
        };
        match c {
            '(' => self.parse_group(depth),
            '[' => {
                self.pos += 1;
                self.parse_class().map(|class| XeRegexNode::Class(Rc::new(class)))
            }
            '.' => {
                self.pos += 1;
                Ok(XeRegexNode::Any)
            }
            '^' => {
                self.pos += 1;
                Ok(XeRegexNode::Assert(if self.multi_line { XeRegexAssert::LineStart } else { XeRegexAssert::TextStart }))
            }
            '$' => {
                self.pos += 1;
                Ok(XeRegexNode::Assert(if self.multi_line { XeRegexAssert::LineEnd } else { XeRegexAssert::TextEnd }))
            }
            '\\' => {
                self.pos += 1;
                Ok(match self.parse_escape(false)? {
                    XeRegexEscape::Char(c) => XeRegexNode::Literal(c),
                    XeRegexEscape::Item(item) => XeRegexNode::Class(Rc::new(XeRegexClass {
                        negated: false,
                        items: vec![item],
                    })),
                    XeRegexEscape::Assert(a) => XeRegexNode::Assert(a),
                })
            }
            '*' | '+' | '?' => Err(format!("nothing to repeat: \"{}\" must follow something", c)),
            '{' if self.parse_braces().is_some() => Err("nothing to repeat: \"{\" must follow something".to_string()),
            _ => {
                self.pos += 1;
                Ok(XeRegexNode::Literal(c))
            }
        }
    }

    fn parse_group(&mut self, depth: usize) -> Result<XeRegexNode, String> {
        self.pos += 1;
        let mut index = None;
        if self.peek() == Some('?') {
            match self.peek_at(1) {
                Some(':') => self.pos += 2,
                Some('=') | Some('!') => return Err("lookahead (?= and (?! is not supported".to_string()),
                Some('<') if matches!(self.peek_at(2), Some('=') | Some('!')) => {
                    return Err("lookbehind (?<= and (?<! is not supported".to_string());
                }
                Some('P') | Some('<') | Some('\'') => return Err("named groups are not supported".to_string()),
                Some(c) if c.is_ascii_alphabetic() || c == '-' => {
                    let mut end = self.pos + 1;
                    while self.chars.get(end).is_some_and(|c| c.is_ascii_alphabetic() || *c == '-') {
                        end += 1;
                    }
                    if self.chars.get(end) == Some(&':') {
                        return Err("scoped inline flags like (?i:...) are not supported".to_string());
                    }
                    return Err("inline flags like (?i) are only supported at the very start of the pattern".to_string());
                }
                Some(c) => return Err(format!("unsupported group syntax \"(?{}\"", c)),
                None => return Err("missing ), unterminated subpattern".to_string()),
            }
        } else {
            self.groups += 1;
            index = Some(self.groups);
        }
        let inner = self.parse_alternation(depth + 1)?;
        if self.peek() != Some(')') {
            return Err("missing ), unterminated subpattern".to_string());
        }
        self.pos += 1;
        Ok(XeRegexNode::Group(Box::new(inner), index))
    }

    fn parse_hex(&mut self, digits: usize, escape: char) -> Result<char, String> {
        let mut value: u32 = 0;
        for _ in 0..digits {
            match self.peek().and_then(|c| c.to_digit(16)) {
                Some(d) => {
                    value = value * 16 + d;
                    self.pos += 1;
                }
                None => return Err(format!("bad escape \"\\{}\": expected {} hex digits", escape, digits)),
            }
        }
        char::from_u32(value).ok_or_else(|| format!("bad escape \"\\{}\": {:X} is not a valid character", escape, value))
    }

    fn parse_escape(&mut self, in_class: bool) -> Result<XeRegexEscape, String> {
        let c = match self.peek() {
            Some(c) => c,
            None => return Err("the pattern ends with a lone backslash".to_string()),
        };
        self.pos += 1;
        Ok(match c {
            'n' => XeRegexEscape::Char('\n'),
            't' => XeRegexEscape::Char('\t'),
            'r' => XeRegexEscape::Char('\r'),
            'f' => XeRegexEscape::Char('\x0c'),
            'v' => XeRegexEscape::Char('\x0b'),
            '0' => {
                if self.peek().is_some_and(|d| d.is_ascii_digit()) {
                    return Err("octal escapes are not supported; use \\xHH".to_string());
                }
                XeRegexEscape::Char('\0')
            }
            'x' => XeRegexEscape::Char(self.parse_hex(2, 'x')?),
            'u' => XeRegexEscape::Char(self.parse_hex(4, 'u')?),
            'd' => XeRegexEscape::Item(XeRegexClassItem::Digit(false)),
            'D' => XeRegexEscape::Item(XeRegexClassItem::Digit(true)),
            'w' => XeRegexEscape::Item(XeRegexClassItem::Word(false)),
            'W' => XeRegexEscape::Item(XeRegexClassItem::Word(true)),
            's' => XeRegexEscape::Item(XeRegexClassItem::Space(false)),
            'S' => XeRegexEscape::Item(XeRegexClassItem::Space(true)),
            'b' if in_class => XeRegexEscape::Char('\x08'),
            'b' => XeRegexEscape::Assert(XeRegexAssert::WordBoundary),
            'B' if !in_class => XeRegexEscape::Assert(XeRegexAssert::NotWordBoundary),
            '1'..='9' => return Err(format!("backreferences like \"\\{}\" are not supported", c)),
            c if c.is_ascii_alphanumeric() => return Err(format!("bad escape \"\\{}\"", c)),
            c => XeRegexEscape::Char(c),
        })
    }

    fn parse_class(&mut self) -> Result<XeRegexClass, String> {
        let mut class = XeRegexClass {
            negated: false,
            items: Vec::new(),
        };
        if self.peek() == Some('^') {
            self.pos += 1;
            class.negated = true;
        }
        let mut first = true;
        loop {
            let c = match self.peek() {
                Some(c) => c,
                None => return Err("unterminated character set: missing ]".to_string()),
            };
            if c == ']' && !first {
                self.pos += 1;
                return Ok(class);
            }
            first = false;
            let start = self.parse_class_element()?;
            if self.peek() == Some('-') && self.peek_at(1).is_some_and(|n| n != ']') {
                self.pos += 1;
                let end = self.parse_class_element()?;
                match (start, end) {
                    (XeRegexEscape::Char(lo), XeRegexEscape::Char(hi)) => {
                        if lo > hi {
                            return Err(format!("bad character range {}-{}", lo, hi));
                        }
                        class.items.push(XeRegexClassItem::Range(lo, hi));
                    }
                    _ => return Err("bad character range: a range cannot start or end with a class such as \\d or \\w".to_string()),
                }
            } else {
                match start {
                    XeRegexEscape::Char(c) => class.items.push(XeRegexClassItem::Range(c, c)),
                    XeRegexEscape::Item(item) => class.items.push(item),
                    XeRegexEscape::Assert(_) => return Err("bad escape in character set".to_string()),
                }
            }
        }
    }

    fn parse_class_element(&mut self) -> Result<XeRegexEscape, String> {
        match self.peek() {
            Some('\\') => {
                self.pos += 1;
                match self.parse_escape(true)? {
                    XeRegexEscape::Assert(_) => Err("bad escape \"\\B\" in character set".to_string()),
                    other => Ok(other),
                }
            }
            Some(c) => {
                self.pos += 1;
                Ok(XeRegexEscape::Char(c))
            }
            None => Err("unterminated character set: missing ]".to_string()),
        }
    }
}

fn xe_regex_nullable(node: &XeRegexNode) -> bool {
    match node {
        XeRegexNode::Empty | XeRegexNode::Assert(_) => true,
        XeRegexNode::Literal(_) | XeRegexNode::Any | XeRegexNode::Class(_) => false,
        XeRegexNode::Group(inner, _) => xe_regex_nullable(inner),
        XeRegexNode::Concat(items) => items.iter().all(xe_regex_nullable),
        XeRegexNode::Alternate(branches) => branches.iter().any(xe_regex_nullable),
        XeRegexNode::Repeat { node, min, .. } => *min == 0 || xe_regex_nullable(node),
    }
}

fn xe_regex_is_void(node: &XeRegexNode) -> bool {
    match node {
        XeRegexNode::Empty => true,
        XeRegexNode::Group(inner, None) => xe_regex_is_void(inner),
        XeRegexNode::Concat(items) => items.iter().all(xe_regex_is_void),
        XeRegexNode::Repeat { node, max, .. } => *max == Some(0) || xe_regex_is_void(node),
        _ => false,
    }
}

struct XeRegexCompiler {
    insts: Vec<XeRegexInst>,
    slots: usize,
    ignore_case: bool,
    dot_all: bool,
}

impl XeRegexCompiler {
    fn emit(&mut self, inst: XeRegexInst) -> Result<usize, String> {
        if self.insts.len() >= XE_REGEX_MAX_PROGRAM {
            return Err("the pattern is too large once its repetitions are expanded".to_string());
        }
        self.insts.push(inst);
        Ok(self.insts.len() - 1)
    }

    fn add_slot(&mut self) -> Result<(), String> {
        if self.slots >= XE_REGEX_MAX_SLOTS {
            return Err("the pattern is too large once its repetitions are expanded".to_string());
        }
        self.slots += 1;
        Ok(())
    }

    fn patch_split(&mut self, at: usize, prefer: usize, other: usize, greedy: bool) {
        self.insts[at] = if greedy {
            XeRegexInst::Split(prefer, other)
        } else {
            XeRegexInst::Split(other, prefer)
        };
    }

    /// A loop over a body that can match empty: it stops after an empty iteration, alternating two body copies.
    fn compile_empty_safe_loop(&mut self, node: &XeRegexNode, greedy: bool) -> Result<(), String> {
        let mark = self.slots;
        self.add_slot()?;
        let head_a = self.emit(XeRegexInst::Split(0, 0))?;
        self.emit(XeRegexInst::Save(mark))?;
        self.compile(node)?;
        let check_a = self.emit(XeRegexInst::IfEmpty(mark, 0, 0))?;
        let head_b = self.emit(XeRegexInst::Split(0, 0))?;
        self.emit(XeRegexInst::Save(mark))?;
        self.compile(node)?;
        let check_b = self.emit(XeRegexInst::IfEmpty(mark, 0, 0))?;
        let exit = self.insts.len();
        self.patch_split(head_a, head_a + 1, exit, greedy);
        self.patch_split(head_b, head_b + 1, exit, greedy);
        self.insts[check_a] = XeRegexInst::IfEmpty(mark, exit, head_b);
        self.insts[check_b] = XeRegexInst::IfEmpty(mark, exit, head_a);
        Ok(())
    }

    fn compile(&mut self, node: &XeRegexNode) -> Result<(), String> {
        match node {
            XeRegexNode::Empty => {}
            XeRegexNode::Literal(c) => {
                let inst = if self.ignore_case && (xe_regex_fold(*c) != *c || xe_regex_upper(*c) != *c) {
                    XeRegexInst::CharFold(xe_regex_fold(*c))
                } else {
                    XeRegexInst::Char(*c)
                };
                self.emit(inst)?;
            }
            XeRegexNode::Any => {
                let inst = if self.dot_all { XeRegexInst::Any } else { XeRegexInst::AnyNoNewline };
                self.emit(inst)?;
            }
            XeRegexNode::Class(class) => {
                self.emit(XeRegexInst::Class(class.clone()))?;
            }
            XeRegexNode::Assert(a) => {
                self.emit(XeRegexInst::Assert(*a))?;
            }
            XeRegexNode::Group(inner, index) => {
                if let Some(i) = index {
                    self.emit(XeRegexInst::Save(2 * i))?;
                }
                self.compile(inner)?;
                if let Some(i) = index {
                    self.emit(XeRegexInst::Save(2 * i + 1))?;
                }
            }
            XeRegexNode::Concat(items) => {
                for item in items {
                    self.compile(item)?;
                }
            }
            XeRegexNode::Alternate(branches) => {
                let mut jumps = Vec::new();
                for (i, branch) in branches.iter().enumerate() {
                    if i + 1 < branches.len() {
                        let split = self.emit(XeRegexInst::Split(0, 0))?;
                        self.compile(branch)?;
                        jumps.push(self.emit(XeRegexInst::Jump(0))?);
                        let next = self.insts.len();
                        self.patch_split(split, split + 1, next, true);
                    } else {
                        self.compile(branch)?;
                    }
                }
                let end = self.insts.len();
                for jump in jumps {
                    self.insts[jump] = XeRegexInst::Jump(end);
                }
            }
            XeRegexNode::Repeat { node, min, max, greedy } => {
                if *max == Some(0) || xe_regex_is_void(node) {
                    return Ok(());
                }
                let nullable = xe_regex_nullable(node);
                let fixed = match max {
                    None if *min > 0 && !nullable => *min - 1,
                    _ => *min,
                };
                for _ in 0..fixed {
                    self.compile(node)?;
                }
                match max {
                    None if nullable => self.compile_empty_safe_loop(node, *greedy)?,
                    None => {
                        let entry = if *min == 0 { Some(self.emit(XeRegexInst::Split(0, 0))?) } else { None };
                        let body = self.insts.len();
                        self.compile(node)?;
                        let back = self.emit(XeRegexInst::Split(0, 0))?;
                        let exit = self.insts.len();
                        self.patch_split(back, body, exit, *greedy);
                        if let Some(entry) = entry {
                            self.patch_split(entry, body, exit, *greedy);
                        }
                    }
                    Some(max) => {
                        let mark = self.slots;
                        if nullable && *max > *min {
                            self.add_slot()?;
                        }
                        let mut splits = Vec::new();
                        let mut checks = Vec::new();
                        for i in *min..*max {
                            splits.push(self.emit(XeRegexInst::Split(0, 0))?);
                            if nullable {
                                self.emit(XeRegexInst::Save(mark))?;
                            }
                            self.compile(node)?;
                            if nullable && i + 1 < *max {
                                checks.push(self.emit(XeRegexInst::IfEmpty(mark, 0, 0))?);
                            }
                        }
                        let exit = self.insts.len();
                        for split in splits {
                            self.patch_split(split, split + 1, exit, *greedy);
                        }
                        for check in checks {
                            self.insts[check] = XeRegexInst::IfEmpty(mark, exit, check + 1);
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

struct XeRegexThreads {
    sparse: Vec<usize>,
    dense: Vec<usize>,
    len: usize,
    leaves: Vec<usize>,
    caps: Vec<usize>,
}

impl XeRegexThreads {
    fn new(size: usize) -> XeRegexThreads {
        XeRegexThreads {
            sparse: vec![0; size],
            dense: vec![0; size],
            len: 0,
            leaves: Vec::new(),
            caps: Vec::new(),
        }
    }

    fn clear(&mut self) {
        self.len = 0;
        self.leaves.clear();
        self.caps.clear();
    }

    fn visit(&mut self, pc: usize) -> bool {
        let i = self.sparse[pc];
        if i < self.len && self.dense[i] == pc {
            return false;
        }
        self.sparse[pc] = self.len;
        self.dense[self.len] = pc;
        self.len += 1;
        true
    }
}

enum XeRegexFrame {
    Explore(usize),
    Restore(usize, usize),
}

struct XeRegexVm {
    current: XeRegexThreads,
    next: XeRegexThreads,
    scratch: Vec<usize>,
    stack: Vec<XeRegexFrame>,
}

struct XeRegexProgram {
    insts: Vec<XeRegexInst>,
    groups: usize,
    slots: usize,
    ignore_case: bool,
    first: Option<Vec<usize>>,
    vm: RefCell<Option<XeRegexVm>>,
}

fn xe_regex_assert_holds(kind: XeRegexAssert, text: &str, at: usize) -> bool {
    let prev = text[..at].chars().next_back();
    let next = text[at..].chars().next();
    match kind {
        XeRegexAssert::TextStart => at == 0,
        XeRegexAssert::TextEnd => at == text.len(),
        XeRegexAssert::LineStart => prev.is_none() || prev == Some('\n'),
        XeRegexAssert::LineEnd => next.is_none() || next == Some('\n'),
        XeRegexAssert::WordBoundary => prev.is_some_and(xe_regex_is_word) != next.is_some_and(xe_regex_is_word),
        XeRegexAssert::NotWordBoundary => prev.is_some_and(xe_regex_is_word) == next.is_some_and(xe_regex_is_word),
    }
}

impl XeRegexProgram {
    fn consumes(&self, pc: usize, c: char) -> bool {
        match &self.insts[pc] {
            XeRegexInst::Char(x) => c == *x,
            XeRegexInst::CharFold(x) => xe_regex_fold(c) == *x,
            XeRegexInst::Any => true,
            XeRegexInst::AnyNoNewline => c != '\n',
            XeRegexInst::Class(class) => class.matches(c, self.ignore_case),
            _ => false,
        }
    }

    fn first_instructions(&self) -> Option<Vec<usize>> {
        let mut seen = vec![false; self.insts.len()];
        let mut stack = vec![0];
        let mut first = Vec::new();
        while let Some(pc) = stack.pop() {
            if seen[pc] {
                continue;
            }
            seen[pc] = true;
            match self.insts[pc] {
                XeRegexInst::Match => return None,
                XeRegexInst::Split(a, b) => {
                    stack.push(b);
                    stack.push(a);
                }
                XeRegexInst::Jump(a) => stack.push(a),
                XeRegexInst::Save(_) | XeRegexInst::Assert(_) => stack.push(pc + 1),
                XeRegexInst::IfEmpty(_, a, b) => {
                    stack.push(b);
                    stack.push(a);
                }
                _ => first.push(pc),
            }
        }
        if first.len() > 16 { None } else { Some(first) }
    }

    fn add_thread(&self, list: &mut XeRegexThreads, stack: &mut Vec<XeRegexFrame>, scratch: &mut [usize], start: usize, text: &str, at: usize) {
        stack.push(XeRegexFrame::Explore(start));
        while let Some(frame) = stack.pop() {
            let mut pc = match frame {
                XeRegexFrame::Restore(slot, value) => {
                    scratch[slot] = value;
                    continue;
                }
                XeRegexFrame::Explore(pc) => pc,
            };
            loop {
                if !list.visit(pc) {
                    break;
                }
                match self.insts[pc] {
                    XeRegexInst::Jump(target) => pc = target,
                    XeRegexInst::Split(prefer, other) => {
                        stack.push(XeRegexFrame::Explore(other));
                        pc = prefer;
                    }
                    XeRegexInst::Save(slot) => {
                        stack.push(XeRegexFrame::Restore(slot, scratch[slot]));
                        scratch[slot] = at;
                        pc += 1;
                    }
                    XeRegexInst::IfEmpty(slot, empty, other) => {
                        pc = if scratch[slot] == at { empty } else { other };
                    }
                    XeRegexInst::Assert(kind) => {
                        if !xe_regex_assert_holds(kind, text, at) {
                            break;
                        }
                        pc += 1;
                    }
                    _ => {
                        list.leaves.push(pc);
                        list.caps.extend_from_slice(scratch);
                        break;
                    }
                }
            }
        }
    }

    /// Leftmost-first search from `start`; `forbid_empty_at` rejects an empty match at that position.
    fn search(&self, vm: &mut XeRegexVm, text: &str, start: usize, forbid_empty_at: Option<usize>) -> Option<Vec<usize>> {
        let slots = self.slots;
        let XeRegexVm { current, next, scratch, stack } = vm;
        current.clear();
        let mut matched: Option<Vec<usize>> = None;
        let mut at = start;
        loop {
            if matched.is_none() {
                if current.leaves.is_empty() {
                    if let Some(first) = &self.first {
                        match text[at..].char_indices().find(|&(_, c)| first.iter().any(|&pc| self.consumes(pc, c))) {
                            Some((offset, _)) => at += offset,
                            None => return None,
                        }
                    }
                }
                for slot in scratch.iter_mut() {
                    *slot = XE_REGEX_UNSET;
                }
                scratch[0] = at;
                self.add_thread(current, stack, scratch, 0, text, at);
            }
            if current.leaves.is_empty() && (matched.is_some() || at >= text.len()) {
                break;
            }
            let c = text[at..].chars().next();
            let next_at = at + c.map_or(0, |c| c.len_utf8());
            next.clear();
            for i in 0..current.leaves.len() {
                let pc = current.leaves[i];
                let caps = &current.caps[i * slots..(i + 1) * slots];
                if let XeRegexInst::Match = self.insts[pc] {
                    if forbid_empty_at == Some(at) && caps[0] == at {
                        continue;
                    }
                    let mut found = caps.to_vec();
                    found[1] = at;
                    matched = Some(found);
                    break;
                }
                if let Some(c) = c {
                    if self.consumes(pc, c) {
                        scratch.copy_from_slice(caps);
                        self.add_thread(next, stack, scratch, pc + 1, text, next_at);
                    }
                }
            }
            std::mem::swap(current, next);
            if c.is_none() {
                break;
            }
            at = next_at;
        }
        matched
    }

    fn with_vm<R>(&self, body: impl FnOnce(&mut XeRegexVm) -> R) -> R {
        let mut cell = self.vm.borrow_mut();
        let vm = cell.get_or_insert_with(|| XeRegexVm {
            current: XeRegexThreads::new(self.insts.len()),
            next: XeRegexThreads::new(self.insts.len()),
            scratch: vec![XE_REGEX_UNSET; self.slots],
            stack: Vec::new(),
        });
        body(vm)
    }

    fn find_all(&self, text: &str) -> Vec<Vec<usize>> {
        self.with_vm(|vm| {
            let mut found = Vec::new();
            let mut pos = 0;
            let mut forbid = None;
            while pos <= text.len() {
                match self.search(vm, text, pos, forbid) {
                    Some(caps) => {
                        forbid = if caps[0] == caps[1] { Some(caps[1]) } else { None };
                        pos = caps[1];
                        found.push(caps);
                    }
                    None => break,
                }
            }
            found
        })
    }

    fn find(&self, text: &str) -> Option<Vec<usize>> {
        self.with_vm(|vm| self.search(vm, text, 0, None))
    }
}

fn xe_regex_parse(pattern: &str) -> Result<XeRegexProgram, String> {
    let mut parser = XeRegexParser {
        chars: pattern.chars().collect(),
        pos: 0,
        groups: 0,
        ignore_case: false,
        multi_line: false,
        dot_all: false,
    };
    parser.parse_flags()?;
    let node = parser.parse_alternation(0)?;
    if parser.pos < parser.chars.len() {
        return Err("unbalanced parenthesis: \")\" has no matching \"(\"".to_string());
    }
    let mut compiler = XeRegexCompiler {
        insts: Vec::new(),
        slots: 2 * (parser.groups + 1),
        ignore_case: parser.ignore_case,
        dot_all: parser.dot_all,
    };
    compiler.compile(&node)?;
    compiler.emit(XeRegexInst::Match)?;
    let mut program = XeRegexProgram {
        slots: compiler.slots,
        insts: compiler.insts,
        groups: parser.groups,
        ignore_case: parser.ignore_case,
        first: None,
        vm: RefCell::new(None),
    };
    program.first = program.first_instructions();
    Ok(program)
}

thread_local! {
    static XE_REGEX_CACHE: RefCell<HashMap<String, Rc<XeRegexProgram>>> = RefCell::new(HashMap::new());
}

fn xe_regex_compile(pattern: &str) -> Rc<XeRegexProgram> {
    if let Some(program) = XE_REGEX_CACHE.with(|cache| cache.borrow().get(pattern).cloned()) {
        return program;
    }
    let program = match xe_regex_parse(pattern) {
        Ok(program) => Rc::new(program),
        Err(reason) => xe_raise("ValueError", &format!("invalid regular expression \"{}\": {}", pattern, reason)),
    };
    XE_REGEX_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() >= 256 {
            cache.clear();
        }
        cache.insert(pattern.to_string(), program.clone());
    });
    program
}

fn xe_regex_match_value(program: &XeRegexProgram, text: &str, caps: &[usize]) -> XeValue {
    let items = (0..=program.groups)
        .map(|g| {
            let (s, e) = (caps[2 * g], caps[2 * g + 1]);
            if s == XE_REGEX_UNSET || e == XE_REGEX_UNSET {
                XeValue::None
            } else {
                XeValue::from(text[s..e].to_string())
            }
        })
        .collect();
    xe_list(items)
}

enum XeRegexPiece {
    Text(String),
    Group(usize),
}

fn xe_regex_parse_replacement(replacement: &str, groups: usize) -> Vec<XeRegexPiece> {
    let fail = |reason: String| -> ! { xe_raise("ValueError", &format!("invalid replacement \"{}\": {}", replacement, reason)) };
    let chars: Vec<char> = replacement.chars().collect();
    let mut pieces = Vec::new();
    let mut literal = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '$' {
            literal.push(chars[i]);
            i += 1;
            continue;
        }
        let group = match chars.get(i + 1) {
            Some('$') => {
                literal.push('$');
                i += 2;
                continue;
            }
            Some(d) if d.is_ascii_digit() => {
                let mut end = i + 1;
                while end < chars.len() && end < i + 3 && chars[end].is_ascii_digit() {
                    end += 1;
                }
                let number: String = chars[i + 1..end].iter().collect();
                i = end;
                number.parse::<usize>().unwrap_or(usize::MAX)
            }
            Some('{') => {
                let mut end = i + 2;
                while end < chars.len() && chars[end].is_ascii_digit() {
                    end += 1;
                }
                if end == i + 2 || chars.get(end) != Some(&'}') {
                    fail("\"${\" must be followed by a group number and \"}\"".to_string());
                }
                let number: String = chars[i + 2..end].iter().collect();
                i = end + 1;
                number.parse::<usize>().unwrap_or(usize::MAX)
            }
            _ => fail("\"$\" must be followed by a group number, \"{number}\" or another \"$\"".to_string()),
        };
        if group > groups {
            let has = match groups {
                0 => "no groups".to_string(),
                1 => "only 1 group".to_string(),
                n => format!("only {} groups", n),
            };
            fail(format!("there is no group {}; the pattern has {}", group, has));
        }
        if !literal.is_empty() {
            pieces.push(XeRegexPiece::Text(std::mem::take(&mut literal)));
        }
        pieces.push(XeRegexPiece::Group(group));
    }
    if !literal.is_empty() {
        pieces.push(XeRegexPiece::Text(literal));
    }
    pieces
}

fn xe_builtin_regex_test(text: &str, pattern: &str) -> bool {
    xe_regex_compile(pattern).find(text).is_some()
}

fn xe_builtin_regex_find(text: &str, pattern: &str) -> XeValue {
    let program = xe_regex_compile(pattern);
    match program.find(text) {
        Some(caps) => xe_regex_match_value(&program, text, &caps),
        None => XeValue::None,
    }
}

fn xe_builtin_regex_find_all(text: &str, pattern: &str) -> XeValue {
    let program = xe_regex_compile(pattern);
    let matches = program.find_all(text);
    xe_list(matches.iter().map(|caps| xe_regex_match_value(&program, text, caps)).collect())
}

fn xe_builtin_regex_replace(text: &str, pattern: &str, replacement: &str) -> String {
    let program = xe_regex_compile(pattern);
    let pieces = xe_regex_parse_replacement(replacement, program.groups);
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for caps in program.find_all(text) {
        out.push_str(&text[last..caps[0]]);
        for piece in &pieces {
            match piece {
                XeRegexPiece::Text(s) => out.push_str(s),
                XeRegexPiece::Group(g) => {
                    let (s, e) = (caps[2 * g], caps[2 * g + 1]);
                    if s != XE_REGEX_UNSET && e != XE_REGEX_UNSET {
                        out.push_str(&text[s..e]);
                    }
                }
            }
        }
        last = caps[1];
    }
    out.push_str(&text[last..]);
    out
}

fn xe_builtin_regex_split(text: &str, pattern: &str) -> XeValue {
    let program = xe_regex_compile(pattern);
    let mut pieces = Vec::new();
    let mut last = 0;
    for caps in program.find_all(text) {
        pieces.push(XeValue::from(text[last..caps[0]].to_string()));
        last = caps[1];
    }
    pieces.push(XeValue::from(text[last..].to_string()));
    xe_list(pieces)
}
