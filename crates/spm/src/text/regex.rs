use thiserror::Error;
use unicode_properties::{GeneralCategory, GeneralCategoryGroup, UnicodeGeneralCategory};

const PROGRAM_LIMIT: usize = 100_000;
const NESTING_LIMIT: usize = 200;
const STEP_BUDGET: u64 = 10_000_000;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub(crate) enum RegexError {
    #[error("unexpected end after \\")]
    EscapeAtEnd,
    #[error("invalid \\{0} escape")]
    BadEscape(char),
    #[error("unclosed (")]
    UnclosedGroup,
    #[error("unmatched )")]
    UnmatchedParen,
    #[error("unsupported (? group")]
    BadGroup,
    #[error("unclosed [")]
    UnclosedClass,
    #[error("invalid range in [...]")]
    BadRange,
    #[error("unknown class [:{0}:]")]
    UnknownClass(String),
    #[error("invalid [.{0}.] or [={0}=] element")]
    BadElement(String),
    #[error("unexpected escape in [...]")]
    BadClassEscape,
    #[error("nothing to repeat")]
    NothingToRepeat,
    #[error("invalid {{}} repetition")]
    BadInterval,
    #[error("back-reference to group {0}, which is not closed before it")]
    BadBackReference(usize),
    #[error("the pattern is too large")]
    TooLarge,
    #[error("the pattern is nested too deeply")]
    TooDeep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Set {
    Digit,
    Space,
    Word,
    Alpha,
    Alnum,
    Upper,
    Lower,
    Punct,
    Xdigit,
    Blank,
    Cntrl,
    Print,
    Graph,
}

fn is_word(c: char) -> bool {
    c == '_'
        || c.is_alphabetic()
        || matches!(c, '\u{200c}' | '\u{200d}')
        || matches!(c.general_category_group(), GeneralCategoryGroup::Mark)
        || matches!(c.general_category(), GeneralCategory::DecimalNumber | GeneralCategory::ConnectorPunctuation)
}

fn is_digit(c: char) -> bool {
    c.general_category() == GeneralCategory::DecimalNumber
}

fn in_set(set: Set, c: char) -> bool {
    match set {
        Set::Digit => is_digit(c),
        Set::Space => c.is_whitespace(),
        Set::Word => is_word(c),
        Set::Alpha => c.is_alphabetic(),
        Set::Alnum => c.is_alphabetic() || is_digit(c),
        Set::Upper => c.is_uppercase(),
        Set::Lower => c.is_lowercase(),
        Set::Punct => matches!(c.general_category_group(), GeneralCategoryGroup::Punctuation | GeneralCategoryGroup::Symbol),
        Set::Xdigit => c.is_ascii_hexdigit(),
        Set::Blank => matches!(c, ' ' | '\t'),
        Set::Cntrl => c.is_control(),
        Set::Print => !c.is_control(),
        Set::Graph => !c.is_control() && !c.is_whitespace(),
    }
}

fn set_named(name: &str) -> Option<Set> {
    Some(match name {
        "d" | "digit" => Set::Digit,
        "s" | "space" => Set::Space,
        "w" => Set::Word,
        "alpha" => Set::Alpha,
        "alnum" => Set::Alnum,
        "upper" => Set::Upper,
        "lower" => Set::Lower,
        "punct" => Set::Punct,
        "xdigit" => Set::Xdigit,
        "blank" => Set::Blank,
        "cntrl" => Set::Cntrl,
        "print" => Set::Print,
        "graph" => Set::Graph,
        _ => return None,
    })
}

#[derive(Debug, Clone, Default)]
struct Class {
    negated: bool,
    ranges: Vec<(u32, u32)>,
    sets: Vec<(Set, bool)>,
}

impl Class {
    fn single(set: Set, negated: bool) -> Self {
        Self { negated: false, ranges: Vec::new(), sets: vec![(set, negated)] }
    }

    fn matches(&self, c: char) -> bool {
        let code = u32::from(c);
        let inside = self.ranges.iter().any(|&(low, high)| (low..=high).contains(&code)) || self.sets.iter().any(|&(set, negated)| in_set(set, c) != negated);
        inside != self.negated
    }
}

#[derive(Debug, Clone)]
enum Node {
    Empty,
    Char(u32),
    Any,
    Class(usize),
    Start,
    End,
    Boundary(bool),
    Group(Box<Node>, Option<usize>),
    Look { behind: bool, negate: bool, node: Box<Node> },
    Backref(usize),
    Concat(Vec<Node>),
    Alternation(Vec<Node>),
    Repeat { node: Box<Node>, min: u32, max: Option<u32>, greedy: bool },
}

struct Parser {
    pattern: Vec<char>,
    at: usize,
    classes: Vec<Class>,
    groups: usize,
    open: Vec<usize>,
    depth: usize,
}

fn escape_value(c: char) -> Option<u32> {
    Some(match c {
        '0' => 0,
        'f' => 0x0c,
        'n' => 0x0a,
        'r' => 0x0d,
        't' => 0x09,
        'v' => 0x0b,
        _ => return None,
    })
}

fn class_escape(c: char) -> Option<(Set, bool)> {
    Some(match c {
        'd' => (Set::Digit, false),
        'D' => (Set::Digit, true),
        's' => (Set::Space, false),
        'S' => (Set::Space, true),
        'w' => (Set::Word, false),
        'W' => (Set::Word, true),
        _ => return None,
    })
}

enum ClassItem {
    Char(u32),
    Collating(u32),
    Equivalent(u32),
    Set(Set, bool),
    Dash,
    End,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.pattern.get(self.at).copied()
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.at += 1;
            return true;
        }
        false
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += 1;
        Some(c)
    }

    fn hex(&mut self, escape: char, digits: usize) -> Result<u32, RegexError> {
        let mut value = 0;
        for _ in 0..digits {
            let digit = self.next().and_then(|c| c.to_digit(16)).ok_or(RegexError::BadEscape(escape))?;
            value = value * 16 + digit;
        }
        Ok(value)
    }

    fn disjunction(&mut self) -> Result<Node, RegexError> {
        self.depth += 1;
        if self.depth > NESTING_LIMIT {
            return Err(RegexError::TooDeep);
        }
        let mut branches = vec![self.alternative()?];
        while self.eat('|') {
            branches.push(self.alternative()?);
        }
        self.depth -= 1;
        Ok(if branches.len() == 1 { branches.pop().unwrap_or(Node::Empty) } else { Node::Alternation(branches) })
    }

    fn alternative(&mut self) -> Result<Node, RegexError> {
        let mut terms = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            if let Some(assertion) = self.assertion()? {
                terms.push(assertion);
                continue;
            }
            let mut atom = self.atom()?;
            while let Some((min, max)) = self.quantifier()? {
                let greedy = !self.eat('?');
                atom = Node::Repeat { node: Box::new(atom), min, max, greedy };
            }
            terms.push(atom);
        }
        Ok(match terms.len() {
            0 => Node::Empty,
            1 => terms.pop().unwrap_or(Node::Empty),
            _ => Node::Concat(terms),
        })
    }

    fn assertion(&mut self) -> Result<Option<Node>, RegexError> {
        let rest = &self.pattern[self.at..];
        let (node, used) = match rest {
            ['^', ..] => (Node::Start, 1),
            ['$', ..] => (Node::End, 1),
            ['\\', 'b', ..] => (Node::Boundary(false), 2),
            ['\\', 'B', ..] => (Node::Boundary(true), 2),
            ['(', '?', '=', ..] => return self.look(false, false, 3).map(Some),
            ['(', '?', '!', ..] => return self.look(false, true, 3).map(Some),
            ['(', '?', '<', '=', ..] => return self.look(true, false, 4).map(Some),
            ['(', '?', '<', '!', ..] => return self.look(true, true, 4).map(Some),
            _ => return Ok(None),
        };
        self.at += used;
        Ok(Some(node))
    }

    fn look(&mut self, behind: bool, negate: bool, used: usize) -> Result<Node, RegexError> {
        self.at += used;
        let node = self.disjunction()?;
        if !self.eat(')') {
            return Err(RegexError::UnclosedGroup);
        }
        Ok(Node::Look { behind, negate, node: Box::new(node) })
    }

    fn atom(&mut self) -> Result<Node, RegexError> {
        let Some(c) = self.next() else { return Err(RegexError::NothingToRepeat) };
        match c {
            '.' => Ok(Node::Any),
            '*' | '+' | '?' | '{' => Err(RegexError::NothingToRepeat),
            '[' => self.class(),
            '(' => self.group(),
            '\\' => self.escape(),
            _ => Ok(Node::Char(u32::from(c))),
        }
    }

    fn group(&mut self) -> Result<Node, RegexError> {
        let index = if self.eat('?') {
            if !self.eat(':') {
                return Err(RegexError::BadGroup);
            }
            None
        } else {
            self.groups += 1;
            self.open.push(self.groups);
            Some(self.groups)
        };
        let node = self.disjunction()?;
        if !self.eat(')') {
            return Err(RegexError::UnclosedGroup);
        }
        if index.is_some() {
            self.open.pop();
        }
        Ok(Node::Group(Box::new(node), index))
    }

    fn escape(&mut self) -> Result<Node, RegexError> {
        let c = self.next().ok_or(RegexError::EscapeAtEnd)?;
        if let Some(value) = escape_value(c) {
            return Ok(Node::Char(value));
        }
        if let Some((set, negated)) = class_escape(c) {
            self.classes.push(Class::single(set, negated));
            return Ok(Node::Class(self.classes.len() - 1));
        }
        match c {
            'c' => Ok(Node::Char(u32::from(self.next().ok_or(RegexError::BadEscape('c'))?))),
            'x' => Ok(Node::Char(self.hex('x', 2)?)),
            'u' => Ok(Node::Char(self.hex('u', 4)?)),
            '1'..='9' => {
                let mut index = c.to_digit(10).map_or(0, |d| d as usize);
                while let Some(d) = self.peek().and_then(|d| d.to_digit(10)) {
                    self.at += 1;
                    index = index.saturating_mul(10).saturating_add(d as usize);
                }
                if index > self.groups || self.open.contains(&index) {
                    return Err(RegexError::BadBackReference(index));
                }
                Ok(Node::Backref(index))
            }
            _ => Ok(Node::Char(u32::from(c))),
        }
    }

    fn class_item(&mut self) -> Result<ClassItem, RegexError> {
        let c = self.next().ok_or(RegexError::UnclosedClass)?;
        match c {
            '-' => Ok(ClassItem::Dash),
            ']' => Ok(ClassItem::End),
            '[' if matches!(self.peek(), Some('.' | ':' | '=')) => {
                let kind = self.next().unwrap_or('.');
                let start = self.at;
                while self.peek().is_some_and(|c| c != kind) {
                    self.at += 1;
                }
                let name: String = self.pattern[start..self.at].iter().collect();
                if !(self.eat(kind) && self.eat(']')) {
                    return Err(if kind == ':' { RegexError::UnknownClass(name) } else { RegexError::BadElement(name) });
                }
                if kind == ':' {
                    return set_named(&name).map(|set| ClassItem::Set(set, false)).ok_or(RegexError::UnknownClass(name));
                }
                let mut chars = name.chars();
                match (chars.next(), chars.next()) {
                    (Some(single), None) if kind == '.' => Ok(ClassItem::Collating(u32::from(single))),
                    (Some(single), None) => Ok(ClassItem::Equivalent(u32::from(single))),
                    _ => Err(RegexError::BadElement(name)),
                }
            }
            '\\' => {
                let e = self.next().ok_or(RegexError::UnclosedClass)?;
                if e == 'b' {
                    return Ok(ClassItem::Char(0x08));
                }
                if let Some(value) = escape_value(e) {
                    return Ok(ClassItem::Char(value));
                }
                if let Some((set, negated)) = class_escape(e) {
                    return Ok(ClassItem::Set(set, negated));
                }
                match e {
                    'c' => Ok(ClassItem::Char(u32::from(self.next().ok_or(RegexError::BadEscape('c'))?))),
                    'x' => Ok(ClassItem::Char(self.hex('x', 2)?)),
                    'u' => Ok(ClassItem::Char(self.hex('u', 4)?)),
                    'B' | '1'..='9' => Err(RegexError::BadClassEscape),
                    _ => Ok(ClassItem::Char(u32::from(e))),
                }
            }
            _ => Ok(ClassItem::Char(u32::from(c))),
        }
    }

    fn class(&mut self) -> Result<Node, RegexError> {
        let mut class = Class { negated: self.eat('^'), ..Class::default() };
        let mut last: Option<u32> = None;
        let mut after_set = false;
        let mut first = true;
        loop {
            let item = self.class_item()?;
            match item {
                ClassItem::End => break,
                ClassItem::Char(c) | ClassItem::Collating(c) => {
                    if let Some(previous) = last.replace(c) {
                        class.ranges.push((previous, previous));
                    }
                    after_set = false;
                }
                ClassItem::Set(set, negated) => {
                    if let Some(previous) = last.take() {
                        class.ranges.push((previous, previous));
                    }
                    class.sets.push((set, negated));
                    after_set = true;
                }
                ClassItem::Equivalent(c) => {
                    if let Some(previous) = last.take() {
                        class.ranges.push((previous, previous));
                    }
                    class.ranges.push((c, c));
                    after_set = true;
                }
                ClassItem::Dash if first => last = Some(u32::from('-')),
                ClassItem::Dash => {
                    let checkpoint = self.at;
                    if matches!(self.class_item()?, ClassItem::End) {
                        if let Some(previous) = last.take() {
                            class.ranges.push((previous, previous));
                        }
                        class.ranges.push((u32::from('-'), u32::from('-')));
                        break;
                    }
                    self.at = checkpoint;
                    if after_set {
                        return Err(RegexError::BadRange);
                    }
                    if let Some(low) = last.take() {
                        let high = match self.class_item()? {
                            ClassItem::Char(high) => high,
                            ClassItem::Dash => u32::from('-'),
                            _ => return Err(RegexError::BadRange),
                        };
                        if high < low {
                            return Err(RegexError::BadRange);
                        }
                        class.ranges.push((low, high));
                    } else {
                        last = Some(u32::from('-'));
                    }
                }
            }
            first = false;
        }
        if let Some(previous) = last {
            class.ranges.push((previous, previous));
        }
        self.classes.push(class);
        Ok(Node::Class(self.classes.len() - 1))
    }

    fn count(&mut self) -> Option<u32> {
        let start = self.at;
        let mut value: u32 = 0;
        while let Some(d) = self.peek().and_then(|c| c.to_digit(10)) {
            self.at += 1;
            value = value.saturating_mul(10).saturating_add(d);
        }
        (self.at > start).then_some(value)
    }

    fn quantifier(&mut self) -> Result<Option<(u32, Option<u32>)>, RegexError> {
        let Some(c) = self.peek() else { return Ok(None) };
        let bounds = match c {
            '*' => (0, None),
            '+' => (1, None),
            '?' => (0, Some(1)),
            '{' => {
                self.at += 1;
                let min = self.count().ok_or(RegexError::BadInterval)?;
                let max = if self.eat(',') { self.count() } else { Some(min) };
                if !self.eat('}') || max.is_some_and(|max| max < min) {
                    return Err(RegexError::BadInterval);
                }
                return Ok(Some((min, max)));
            }
            _ => return Ok(None),
        };
        self.at += 1;
        Ok(Some(bounds))
    }
}

#[derive(Debug, Clone, Copy)]
enum Insn {
    Char(u32),
    Any,
    Class(usize),
    Start,
    End,
    Boundary(bool),
    Save(usize),
    Split(usize, usize),
    Jump(usize),
    Backref(usize),
    Repeat { register: usize, body: usize, exit: usize, greedy: bool },
    Look { behind: bool, negate: bool, end: usize, min: usize, max: Option<usize> },
    LookEnd,
    Match,
}

fn width(node: &Node) -> (usize, Option<usize>) {
    match node {
        Node::Empty | Node::Start | Node::End | Node::Boundary(_) | Node::Look { .. } => (0, Some(0)),
        Node::Char(_) | Node::Any | Node::Class(_) => (1, Some(1)),
        Node::Backref(_) => (0, None),
        Node::Group(inner, _) => width(inner),
        Node::Concat(nodes) => nodes.iter().map(width).fold((0, Some(0)), |(min, max), (a, b)| (min + a, max.zip(b).map(|(x, y)| x + y))),
        Node::Alternation(nodes) => {
            let widths: Vec<_> = nodes.iter().map(width).collect();
            let min = widths.iter().map(|w| w.0).min().unwrap_or(0);
            let max = widths.iter().try_fold(0, |m, w| w.1.map(|b| m.max(b)));
            (min, max)
        }
        Node::Repeat { node, min, max, .. } => {
            let (a, b) = width(node);
            let times = |n: u32| usize::try_from(n).unwrap_or(usize::MAX);
            (a.saturating_mul(times(*min)), b.zip(*max).map(|(b, m)| b.saturating_mul(times(m))))
        }
    }
}

struct Compiler {
    program: Vec<Insn>,
    registers: usize,
}

impl Compiler {
    fn push(&mut self, insn: Insn) -> Result<usize, RegexError> {
        if self.program.len() >= PROGRAM_LIMIT {
            return Err(RegexError::TooLarge);
        }
        self.program.push(insn);
        Ok(self.program.len() - 1)
    }

    fn register(&mut self) -> usize {
        self.registers += 1;
        self.registers - 1
    }

    fn emit(&mut self, node: &Node) -> Result<(), RegexError> {
        match node {
            Node::Empty => {}
            Node::Char(c) => {
                self.push(Insn::Char(*c))?;
            }
            Node::Any => {
                self.push(Insn::Any)?;
            }
            Node::Class(i) => {
                self.push(Insn::Class(*i))?;
            }
            Node::Start => {
                self.push(Insn::Start)?;
            }
            Node::End => {
                self.push(Insn::End)?;
            }
            Node::Boundary(negated) => {
                self.push(Insn::Boundary(*negated))?;
            }
            Node::Backref(g) => {
                self.push(Insn::Backref(*g))?;
            }
            Node::Group(inner, index) => {
                if let Some(g) = index {
                    self.push(Insn::Save(2 * g))?;
                    self.emit(inner)?;
                    self.push(Insn::Save(2 * g + 1))?;
                } else {
                    self.emit(inner)?;
                }
            }
            Node::Concat(nodes) => {
                for n in nodes {
                    self.emit(n)?;
                }
            }
            Node::Alternation(nodes) => {
                let mut jumps = Vec::new();
                for (i, n) in nodes.iter().enumerate() {
                    if i + 1 < nodes.len() {
                        let split = self.push(Insn::Split(0, 0))?;
                        self.emit(n)?;
                        jumps.push(self.push(Insn::Jump(0))?);
                        let next = self.program.len();
                        self.program[split] = Insn::Split(split + 1, next);
                    } else {
                        self.emit(n)?;
                    }
                }
                let end = self.program.len();
                for j in jumps {
                    self.program[j] = Insn::Jump(end);
                }
            }
            Node::Look { behind, negate, node } => {
                let (min, max) = width(node);
                let look = self.push(Insn::Look { behind: *behind, negate: *negate, end: 0, min, max })?;
                self.emit(node)?;
                self.push(Insn::LookEnd)?;
                let end = self.program.len();
                self.program[look] = Insn::Look { behind: *behind, negate: *negate, end, min, max };
            }
            Node::Repeat { node, min, max, greedy } => self.repeat(node, *min, *max, *greedy)?,
        }
        Ok(())
    }

    fn repeat(&mut self, node: &Node, min: u32, max: Option<u32>, greedy: bool) -> Result<(), RegexError> {
        match (min, max) {
            (0, None) => self.star(node, greedy),
            (1, None) => {
                let body = self.program.len();
                self.emit(node)?;
                let register = self.register();
                let at = self.program.len();
                self.push(Insn::Repeat { register, body, exit: at + 1, greedy })?;
                Ok(())
            }
            (0, Some(1)) => {
                let register = self.register();
                let at = self.push(Insn::Repeat { register, body: 0, exit: 0, greedy })?;
                self.emit(node)?;
                let exit = self.program.len();
                self.program[at] = Insn::Repeat { register, body: at + 1, exit, greedy };
                Ok(())
            }
            _ => {
                for _ in 0..min {
                    self.emit(node)?;
                }
                let Some(max) = max else { return self.star(node, greedy) };
                let mut pending = Vec::new();
                for _ in min..max {
                    let register = self.register();
                    pending.push((self.push(Insn::Repeat { register, body: 0, exit: 0, greedy })?, register));
                    self.emit(node)?;
                }
                let exit = self.program.len();
                for (at, register) in pending {
                    self.program[at] = Insn::Repeat { register, body: at + 1, exit, greedy };
                }
                Ok(())
            }
        }
    }

    fn star(&mut self, node: &Node, greedy: bool) -> Result<(), RegexError> {
        let register = self.register();
        let at = self.push(Insn::Repeat { register, body: 0, exit: 0, greedy })?;
        self.emit(node)?;
        self.push(Insn::Jump(at))?;
        let exit = self.program.len();
        self.program[at] = Insn::Repeat { register, body: at + 1, exit, greedy };
        Ok(())
    }
}

#[derive(Debug)]
pub(crate) struct Regex {
    program: Vec<Insn>,
    classes: Vec<Class>,
    groups: usize,
    registers: usize,
    first: Option<First>,
}

#[derive(Debug, Clone, Copy)]
enum First {
    Char(u32),
    Class(usize),
}

fn zero_width(node: &Node) -> bool {
    matches!(node, Node::Start | Node::Boundary(_) | Node::Look { .. })
}

fn first_item(node: &Node) -> Option<First> {
    match node {
        Node::Char(c) => Some(First::Char(*c)),
        Node::Class(i) => Some(First::Class(*i)),
        Node::Group(inner, _) => first_item(inner),
        Node::Concat(nodes) => nodes.iter().find(|n| !zero_width(n)).and_then(first_item),
        Node::Repeat { node, min, .. } if *min > 0 => first_item(node),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy)]
struct Context {
    begin: usize,
    prev_avail: bool,
    not_null: bool,
    target: Option<usize>,
}

#[derive(Debug, Clone, Copy)]
enum Frame {
    Branch { pc: usize, pos: usize },
    Slot { index: usize, value: Option<usize> },
    Register { index: usize, value: (usize, u8) },
    Retry { pc: usize, pos: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Exhausted;

struct Machine<'r, 't> {
    regex: &'r Regex,
    text: &'t [char],
    stack: Vec<Frame>,
    slots: Vec<Option<usize>>,
    budget: u64,
}

fn once_more(state: (usize, u8), pos: usize) -> Option<(usize, u8)> {
    let (last, count) = state;
    if count == 0 || last != pos {
        Some((pos, 1))
    } else if count < 2 {
        Some((last, count + 1))
    } else {
        None
    }
}

impl Machine<'_, '_> {
    fn boundary(&self, pos: usize, context: Context) -> bool {
        let left = (pos != context.begin || context.prev_avail) && pos > 0 && is_word(self.text[pos - 1]);
        let right = pos < self.text.len() && is_word(self.text[pos]);
        left != right
    }

    fn backref(&self, group: usize, pos: usize) -> Option<usize> {
        let (start, end) = (self.slots[2 * group]?, self.slots[2 * group + 1]?);
        let captured = self.text.get(start..end)?;
        let candidate = self.text.get(pos..pos + captured.len())?;
        (candidate == captured).then_some(pos + captured.len())
    }

    fn look(&mut self, pc: usize, pos: usize, context: Context) -> Result<bool, Exhausted> {
        let Insn::Look { behind, negate, end, min, max } = self.regex.program[pc] else { return Ok(false) };
        let saved = self.slots.clone();
        let mut registers = vec![(0, 0); self.regex.registers];
        let found = if behind {
            let lowest = max.map_or(0, |max| pos.saturating_sub(max));
            let mut found = false;
            if pos >= min {
                for start in (lowest..=pos - min).rev() {
                    let inner = Context { begin: start, prev_avail: true, not_null: false, target: Some(pos) };
                    if self.run(pc + 1, start, inner, &mut registers)?.is_some() {
                        found = true;
                        break;
                    }
                }
            }
            found
        } else {
            let inner = Context { begin: pos, prev_avail: context.prev_avail, not_null: context.not_null, target: None };
            self.run(pc + 1, pos, inner, &mut registers)?.is_some()
        };
        let _ = end;
        if !found || negate {
            self.slots = saved;
            return Ok(found != negate);
        }
        let inner = std::mem::replace(&mut self.slots, saved);
        for group in 1..=self.regex.groups {
            if inner[2 * group + 1].is_none() {
                continue;
            }
            for index in [2 * group, 2 * group + 1] {
                if self.slots[index] != inner[index] {
                    self.stack.push(Frame::Slot { index, value: self.slots[index] });
                    self.slots[index] = inner[index];
                }
            }
        }
        Ok(true)
    }

    fn run(&mut self, mut pc: usize, mut pos: usize, context: Context, registers: &mut [(usize, u8)]) -> Result<Option<usize>, Exhausted> {
        let base = self.stack.len();
        let text = self.text;
        loop {
            if self.budget == 0 {
                self.stack.truncate(base);
                return Err(Exhausted);
            }
            self.budget -= 1;
            let advance = match self.regex.program[pc] {
                Insn::Char(c) => text.get(pos).is_some_and(|&t| u32::from(t) == c).then_some(pos + 1),
                Insn::Any => text.get(pos).is_some_and(|&t| !matches!(t, '\n' | '\r' | '\u{2028}' | '\u{2029}')).then_some(pos + 1),
                Insn::Class(i) => text.get(pos).is_some_and(|&t| self.regex.classes[i].matches(t)).then_some(pos + 1),
                Insn::Start => (pos == context.begin && !context.prev_avail).then_some(pos),
                Insn::End => (pos == text.len()).then_some(pos),
                Insn::Boundary(negated) => (self.boundary(pos, context) != negated).then_some(pos),
                Insn::Backref(group) => self.backref(group, pos),
                Insn::Save(index) => {
                    self.stack.push(Frame::Slot { index, value: self.slots[index] });
                    self.slots[index] = Some(pos);
                    Some(pos)
                }
                Insn::Split(first, second) => {
                    self.stack.push(Frame::Branch { pc: second, pos });
                    pc = first;
                    continue;
                }
                Insn::Jump(target) => {
                    pc = target;
                    continue;
                }
                Insn::Repeat { register, body, exit, greedy } => {
                    if greedy {
                        if let Some(next) = once_more(registers[register], pos) {
                            self.stack.push(Frame::Branch { pc: exit, pos });
                            self.stack.push(Frame::Register { index: register, value: registers[register] });
                            registers[register] = next;
                            pc = body;
                        } else {
                            pc = exit;
                        }
                    } else {
                        self.stack.push(Frame::Retry { pc, pos });
                        pc = exit;
                    }
                    continue;
                }
                Insn::Look { end, .. } => {
                    if self.look(pc, pos, context)? {
                        pc = end;
                        continue;
                    }
                    None
                }
                Insn::LookEnd | Insn::Match => {
                    let accepted = context.target.is_none_or(|t| t == pos) && !(context.not_null && pos == context.begin);
                    if accepted {
                        self.stack.truncate(base);
                        return Ok(Some(pos));
                    }
                    None
                }
            };
            if let Some(next) = advance {
                pos = next;
                pc += 1;
                continue;
            }
            loop {
                if self.stack.len() == base {
                    return Ok(None);
                }
                match self.stack.pop() {
                    Some(Frame::Slot { index, value }) => self.slots[index] = value,
                    Some(Frame::Register { index, value }) => registers[index] = value,
                    Some(Frame::Branch { pc: resume, pos: at }) => {
                        pc = resume;
                        pos = at;
                        break;
                    }
                    Some(Frame::Retry { pc: at_pc, pos: at }) => {
                        let Insn::Repeat { register, body, .. } = self.regex.program[at_pc] else { continue };
                        if let Some(next) = once_more(registers[register], at) {
                            self.stack.push(Frame::Register { index: register, value: registers[register] });
                            registers[register] = next;
                            pc = body;
                            pos = at;
                            break;
                        }
                    }
                    None => return Ok(None),
                }
            }
        }
    }

    fn search(&mut self, from: usize, prev_avail: bool, not_null: bool, continuous: bool) -> Result<Option<(usize, usize)>, Exhausted> {
        let mut registers = vec![(0, 0); self.regex.registers];
        for start in from..=self.text.len() {
            let skip = self.regex.first.is_some_and(|first| {
                self.text.get(start).is_none_or(|&t| match first {
                    First::Char(c) => u32::from(t) != c,
                    First::Class(i) => !self.regex.classes[i].matches(t),
                })
            });
            if !skip {
                self.slots.fill(None);
                let context = Context { begin: start, prev_avail: prev_avail || start > from, not_null, target: None };
                if let Some(end) = self.run(0, start, context, &mut registers)? {
                    return Ok(Some((start, end)));
                }
            }
            if continuous {
                break;
            }
        }
        Ok(None)
    }

    fn group(&self, n: usize) -> &[char] {
        match (self.slots.get(2 * n).copied().flatten(), self.slots.get(2 * n + 1).copied().flatten()) {
            (Some(start), Some(end)) => self.text.get(start..end).unwrap_or(&[]),
            _ => &[],
        }
    }

    fn expand(&self, template: &[char], prefix: (usize, usize), end: usize, out: &mut Vec<char>) {
        let mut i = 0;
        while i < template.len() {
            if template[i] != '$' {
                out.push(template[i]);
                i += 1;
                continue;
            }
            i += 1;
            let digit = |k: usize| template.get(k).and_then(|c| c.to_digit(10)).map(|d| d as usize);
            match template.get(i) {
                None => out.push('$'),
                Some('$') => {
                    out.push('$');
                    i += 1;
                }
                Some('&') => {
                    out.extend_from_slice(self.group(0));
                    i += 1;
                }
                Some('`') => {
                    out.extend_from_slice(&self.text[prefix.0..prefix.1]);
                    i += 1;
                }
                Some('\'') => {
                    out.extend_from_slice(&self.text[end..]);
                    i += 1;
                }
                Some(_) => match digit(i) {
                    Some(tens) => {
                        let mut n = tens;
                        i += 1;
                        if let Some(ones) = digit(i) {
                            n = n * 10 + ones;
                            i += 1;
                        }
                        if n <= self.regex.groups {
                            out.extend_from_slice(self.group(n));
                        }
                    }
                    None => out.push('$'),
                },
            }
        }
    }
}

impl Regex {
    pub(crate) fn new(pattern: &str) -> Result<Self, RegexError> {
        let mut parser = Parser { pattern: pattern.chars().collect(), at: 0, classes: Vec::new(), groups: 0, open: Vec::new(), depth: 0 };
        let node = parser.disjunction()?;
        if parser.at < parser.pattern.len() {
            return Err(if parser.peek() == Some(')') { RegexError::UnmatchedParen } else { RegexError::UnclosedGroup });
        }
        let mut compiler = Compiler { program: Vec::new(), registers: 0 };
        compiler.push(Insn::Save(0))?;
        compiler.emit(&node)?;
        compiler.push(Insn::Save(1))?;
        compiler.push(Insn::Match)?;
        Ok(Self { program: compiler.program, classes: parser.classes, groups: parser.groups, registers: compiler.registers, first: first_item(&node) })
    }

    pub(crate) fn replace(&self, text: &[char], template: &[char]) -> Result<Vec<char>, Exhausted> {
        let mut machine = Machine { regex: self, text, stack: Vec::new(), slots: vec![None; 2 * self.groups + 2], budget: STEP_BUDGET };
        let mut out = Vec::with_capacity(text.len());
        let mut copied = 0;
        let mut prev_avail = false;
        let mut found = machine.search(0, false, false, false)?;
        while let Some((start, end)) = found {
            out.extend_from_slice(&text[copied..start]);
            machine.expand(template, (copied, start), end, &mut out);
            copied = end;
            let mut from = end;
            if start == end {
                if end == text.len() {
                    break;
                }
                if let Some(next) = machine.search(end, prev_avail, true, true)? {
                    found = Some(next);
                    continue;
                }
                from = end + 1;
            }
            prev_avail = true;
            found = machine.search(from, true, false, false)?;
        }
        out.extend_from_slice(&text[copied..]);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::{Regex, RegexError};

    fn replace(pattern: &str, text: &str, template: &str) -> String {
        let text: Vec<char> = text.chars().collect();
        let template: Vec<char> = template.chars().collect();
        Regex::new(pattern).unwrap().replace(&text, &template).unwrap().into_iter().collect()
    }

    fn error(pattern: &str) -> RegexError {
        Regex::new(pattern).unwrap_err()
    }

    #[test]
    fn literals_classes_and_quantifiers_match_like_ecmascript() {
        assert_eq!(replace("a+", "caaat aa", "x"), "cxt x");
        assert_eq!(replace("[а-я]+", "Привет мир", "_"), "П_ _");
        assert_eq!(replace("[^а-я ]", "Привет мир", "_"), "_ривет мир");
        assert_eq!(replace("\\d{2,3}", "1 12 1234", "#"), "1 # #4");
        assert_eq!(replace("a{2}", "aaaaa", "b"), "bba");
        assert_eq!(replace("a{2,}", "a aa aaaa", "b"), "a b b");
        assert_eq!(replace("a.c", "abc a\nc", "x"), "x a\nc");
        assert_eq!(replace("colou?r", "color colour", "C"), "C C");
        assert_eq!(replace("a+?", "aaa", "x"), "xxx");
        assert_eq!(replace("<.+?>", "<a><b>", "[]"), "[][]");
        assert_eq!(replace("(?:ab)+", "ababx", "_"), "_x");
        assert_eq!(replace("[-a]", "-a-", "x"), "xxx");
        assert_eq!(replace("[a-]", "-a-", "x"), "xxx");
        assert_eq!(replace("[\\w-]+", "ab-c d", "x"), "x x");
        assert_eq!(replace("[]", "abc", "x"), "abc");
        assert_eq!(replace("[^]", "ab", "x"), "xx");
        assert_eq!(replace("[[:digit:]]+", "a12b", "#"), "a#b");
        assert_eq!(replace("\\u0416\\x41", "ЖA", "ok"), "ok");
        assert_eq!(replace("a]}", "a]}", "x"), "x");
        assert_eq!(replace("a**", "aa", "x"), "xx");
    }

    #[test]
    fn unicode_classes_cover_cyrillic_and_digits() {
        assert_eq!(replace("\\w+", "мама_1 папа", "x"), "x x");
        assert_eq!(replace("\\bкот\\b", "кот скот котёнок кот", "x"), "x скот котёнок x");
        assert_eq!(replace("\\s+", "a \u{a0}\tb", " "), "a b");
        assert_eq!(replace("\\D", "a1", "_"), "_1");
    }

    #[test]
    fn groups_backreferences_and_lookaround() {
        assert_eq!(replace("(\\w)\\1", "ммама", "$1"), "мама");
        assert_eq!(replace("(a)|b\\1", "b", "x"), "b");
        assert_eq!(replace("кот(?= )", "кот кот", "кит"), "кит кот");
        assert_eq!(replace("кот(?!$)", "кот кот", "кит"), "кит кот");
        assert_eq!(replace("(?<=к)от", "кот от", "ит"), "кит от");
        assert_eq!(replace("(?<!к)от", "кот от", "ит"), "кот ит");
        assert_eq!(replace("(?=(a))a", "a", "[$1]"), "[a]");
    }

    #[test]
    fn empty_matches_advance_like_std_regex_replace() {
        assert_eq!(replace("", "ab", "-"), "-a-b-");
        assert_eq!(replace("x*", "abxc", "-"), "-a-b--c-");
        assert_eq!(replace("^", "ab", "-"), "-ab");
        assert_eq!(replace("$", "ab", "-"), "ab-");
        assert_eq!(replace("\\b", "ab cd", "|"), "|ab| |cd|");
    }

    #[test]
    fn templates_follow_ecmascript_format_rules() {
        assert_eq!(replace("(a)(b)", "xaby", "[$2$1|$&|$`|$'|$$|$3|$10|$0]"), "x[ba|ab|x|y|$|||ab]y");
        assert_eq!(replace("b", "abcb", "[$`]"), "a[a]c[c]");
        assert_eq!(replace("b", "abc", "$x$"), "a$x$c");
    }

    #[test]
    fn a_pathological_pattern_runs_out_of_steps_instead_of_hanging() {
        let text: Vec<char> = "a".repeat(40).chars().collect();
        assert!(Regex::new("(a*)*b").unwrap().replace(&text, &[]).is_err());
    }

    #[test]
    fn malformed_patterns_are_errors() {
        assert_eq!(error("("), RegexError::UnclosedGroup);
        assert_eq!(error(")"), RegexError::UnmatchedParen);
        assert_eq!(error("[a"), RegexError::UnclosedClass);
        assert_eq!(error("[z-a]"), RegexError::BadRange);
        assert_eq!(error("[\\w-z]"), RegexError::BadRange);
        assert_eq!(error("*a"), RegexError::NothingToRepeat);
        assert_eq!(error("^*"), RegexError::NothingToRepeat);
        assert_eq!(error("a{2,1}"), RegexError::BadInterval);
        assert_eq!(error("a{x}"), RegexError::BadInterval);
        assert_eq!(error("(a)\\2"), RegexError::BadBackReference(2));
        assert_eq!(error("(a\\1)"), RegexError::BadBackReference(1));
        assert_eq!(error("(?i)a"), RegexError::BadGroup);
        assert_eq!(error("\\"), RegexError::EscapeAtEnd);
        assert_eq!(error("\\x4"), RegexError::BadEscape('x'));
        assert_eq!(error("[[:foo:]]"), RegexError::UnknownClass("foo".into()));
        assert_eq!(error("a{100000}"), RegexError::TooLarge);
        assert_eq!(error(&"(".repeat(300)), RegexError::TooDeep);
    }
}
