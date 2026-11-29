//! Formulas (D48, `docs/reference/field-sources.md`): Grid4D's own small
//! expression language for the Formula field and effector. A formula is
//! parsed and checked **once** — against the variables its user offers —
//! and compiled to a short stack program, which then runs per point or
//! clone without allocating. Errors carry the column they were found at.
//!
//! ```text
//! 0.5 + 0.5 * sin(x / 50 + t * 2)
//! index < count / 2 ? 1 : smoothstep(0, 100, length(x, z))
//! ```
//!
//! Numbers, `( )`, `+ - * / %` and `^` (power, right to left), unary `-`
//! and `!`, comparisons `< <= > >= == !=` and `&& ||` (giving 1 or 0),
//! `c ? a : b`, the constant `pi`, the caller's variables and a fixed set of
//! functions ([`FUNCTIONS`]). Every step's result that is not a finite
//! number becomes 0, so a formula never yields NaN or infinity.

use std::{fmt, sync::Arc};

use glam::Vec3;

/// The longest formula accepted (characters).
pub const MAX_LENGTH: usize = 1000;
/// How deeply parentheses, calls and operators may nest.
const MAX_DEPTH: usize = 64;

/// The functions a formula can call, with how many arguments each takes
/// (`length` takes one to three).
pub const FUNCTIONS: [(&str, usize); 23] = [
    ("sin", 1),
    ("cos", 1),
    ("tan", 1),
    ("asin", 1),
    ("acos", 1),
    ("atan", 1),
    ("atan2", 2),
    ("sqrt", 1),
    ("abs", 1),
    ("floor", 1),
    ("ceil", 1),
    ("round", 1),
    ("fract", 1),
    ("sign", 1),
    ("exp", 1),
    ("log", 1),
    ("min", 2),
    ("max", 2),
    ("clamp", 3),
    ("mix", 3),
    ("step", 2),
    ("smoothstep", 3),
    ("noise", 3),
];

/// Every message a [`FormulaError`] can carry (its `key`), for the
/// interface's translations.
pub const ERROR_KEYS: [&str; 18] = [
    "longer than {0} characters",
    "unexpected {0}",
    "`{0}` is not a number",
    "write `&&` for “and”",
    "write `||` for “or”",
    "write `==` to compare",
    "unexpected `{0}`",
    "expected `{0}`, found {1}",
    "nested too deeply",
    "the formula ends too soon",
    "`{0}` is a function: write `{0}(…)`",
    "unknown name `{0}`",
    "`{0}` takes one to three values, not {1}",
    "unknown function `{0}`",
    "`{0}` takes no values, not {1}",
    "`{0}` takes one value, not {1}",
    "`{0}` takes two values, not {1}",
    "`{0}` takes three values, not {1}",
];

/// Why a formula cannot run: what, and the column (1-based, in characters)
/// where it was found. `key` is the English message with `{0}`, `{1}` for
/// `args` (the interface translates the key and fills them in).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormulaError {
    pub column: usize,
    pub key: &'static str,
    pub args: Vec<String>,
}

impl FormulaError {
    fn new(column: usize, key: &'static str, args: &[&str]) -> Self {
        Self {
            column,
            key,
            args: args.iter().map(|a| (*a).to_owned()).collect(),
        }
    }

    /// The English message, its values filled in.
    #[must_use]
    pub fn message(&self) -> String {
        let mut text = self.key.to_owned();
        for (i, arg) in self.args.iter().enumerate() {
            text = text.replace(&format!("{{{i}}}"), arg);
        }
        text
    }
}

impl fmt::Display for FormulaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "column {}: {}", self.column, self.message())
    }
}

impl std::error::Error for FormulaError {}

/// A unary operation or one-argument function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unary {
    Neg,
    Not,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Sqrt,
    Abs,
    Floor,
    Ceil,
    Round,
    Fract,
    Sign,
    Exp,
    Log,
    Length1,
}

/// A binary operation or two-argument function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Binary {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Equal,
    NotEqual,
    And,
    Or,
    Atan2,
    Min,
    Max,
    Step,
    Length2,
}

/// A three-argument operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ternary {
    /// `c ? a : b`, popped as c, a, b.
    Select,
    Clamp,
    Mix,
    Smoothstep,
    Length3,
    Noise,
}

/// One step of a compiled formula.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Const(f32),
    Var(u16),
    Unary(Unary),
    Binary(Binary),
    Ternary(Ternary),
}

/// A checked, compiled formula: run it with [`Program::run`].
#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    ops: Vec<Op>,
    /// The most values on the stack at once.
    depth: usize,
    /// How many variables it expects (the checked list's length).
    variables: usize,
    /// Which of the first 64 variables it reads (bit by index).
    used: u64,
}

impl Program {
    /// Parses and checks `source` against `variables` (their names, in the
    /// order [`Program::run`] receives their values).
    pub fn compile(source: &str, variables: &[&str]) -> Result<Self, FormulaError> {
        if source.chars().count() > MAX_LENGTH {
            return Err(FormulaError::new(
                MAX_LENGTH + 1,
                "longer than {0} characters",
                &[&MAX_LENGTH.to_string()],
            ));
        }
        let tokens = lex(source)?;
        let end = source.chars().count() + 1;
        let mut parser = Parser {
            tokens: &tokens,
            at: 0,
            end,
            variables,
            ops: Vec::new(),
            depth: 0,
        };
        parser.ternary()?;
        if let Some(token) = parser.tokens.get(parser.at) {
            return Err(FormulaError::new(
                token.column,
                "unexpected {0}",
                &[&token.kind.to_string()],
            ));
        }
        let ops = parser.ops;
        // The stack's depth, step by step.
        let mut depth = 0usize;
        let mut most = 0usize;
        for op in &ops {
            depth = match op {
                Op::Const(_) | Op::Var(_) => depth + 1,
                Op::Unary(_) => depth,
                Op::Binary(_) => depth.saturating_sub(1),
                Op::Ternary(_) => depth.saturating_sub(2),
            };
            most = most.max(depth);
        }
        let used = ops.iter().fold(0u64, |bits, op| match op {
            Op::Var(v) if *v < 64 => bits | 1 << v,
            _ => bits,
        });
        Ok(Self {
            ops,
            depth: most,
            variables: variables.len(),
            used,
        })
    }

    /// The formula's value for `values` (one per variable, in the checked
    /// order; missing ones read 0). `stack` is scratch space, reused: once
    /// it has grown, running allocates nothing.
    pub fn run(&self, values: &[f32], stack: &mut Vec<f32>) -> f32 {
        stack.clear();
        stack.reserve(self.depth);
        for op in &self.ops {
            let value = match *op {
                Op::Const(c) => c,
                Op::Var(v) => values.get(usize::from(v)).copied().unwrap_or(0.0),
                Op::Unary(u) => {
                    let a = stack.pop().unwrap_or(0.0);
                    unary(u, a)
                }
                Op::Binary(b) => {
                    let y = stack.pop().unwrap_or(0.0);
                    let x = stack.pop().unwrap_or(0.0);
                    binary(b, x, y)
                }
                Op::Ternary(t) => {
                    let z = stack.pop().unwrap_or(0.0);
                    let y = stack.pop().unwrap_or(0.0);
                    let x = stack.pop().unwrap_or(0.0);
                    ternary(t, x, y, z)
                }
            };
            stack.push(if value.is_finite() { value } else { 0.0 });
        }
        stack.pop().unwrap_or(0.0)
    }

    /// Whether it reads the variable at `index` (of the checked list).
    #[must_use]
    pub const fn uses(&self, index: usize) -> bool {
        index < 64 && self.used & (1 << index) != 0
    }

    /// How many variables it was checked against.
    #[must_use]
    pub const fn variable_count(&self) -> usize {
        self.variables
    }
}

/// A formula as a document keeps it: its text and, once checked against
/// the variables of its user, the program or the error. Cloning is cheap
/// (shared); two are equal when their texts are.
#[derive(Clone, Debug)]
pub struct Formula {
    source: Arc<str>,
    compiled: Result<Arc<Program>, FormulaError>,
}

impl Formula {
    /// `source` checked against `variables`.
    #[must_use]
    pub fn new(source: &str, variables: &[&str]) -> Self {
        Self {
            source: Arc::from(source),
            compiled: Program::compile(source, variables).map(Arc::new),
        }
    }

    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The program, or why there is none.
    pub fn program(&self) -> Result<&Program, &FormulaError> {
        self.compiled.as_deref()
    }

    /// The error, if the formula cannot run.
    #[must_use]
    pub fn error(&self) -> Option<&FormulaError> {
        self.compiled.as_ref().err()
    }

    /// Its value for `values`; 0 when it has an error.
    pub fn run(&self, values: &[f32], stack: &mut Vec<f32>) -> f32 {
        self.compiled.as_ref().map_or(0.0, |p| p.run(values, stack))
    }
}

impl PartialEq for Formula {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
    }
}

fn truth(x: bool) -> f32 {
    if x { 1.0 } else { 0.0 }
}

fn unary(op: Unary, a: f32) -> f32 {
    match op {
        Unary::Neg => -a,
        Unary::Not => truth(a == 0.0),
        Unary::Sin => a.sin(),
        Unary::Cos => a.cos(),
        Unary::Tan => a.tan(),
        Unary::Asin => a.asin(),
        Unary::Acos => a.acos(),
        Unary::Atan => a.atan(),
        Unary::Sqrt => a.sqrt(),
        Unary::Abs => a.abs(),
        Unary::Floor => a.floor(),
        Unary::Ceil => a.ceil(),
        Unary::Round => a.round(),
        Unary::Fract => a - a.floor(),
        Unary::Sign => {
            if a > 0.0 {
                1.0
            } else if a < 0.0 {
                -1.0
            } else {
                0.0
            }
        }
        Unary::Exp => a.exp(),
        Unary::Log => a.ln(),
        Unary::Length1 => a.abs(),
    }
}

fn binary(op: Binary, x: f32, y: f32) -> f32 {
    match op {
        Binary::Add => x + y,
        Binary::Sub => x - y,
        Binary::Mul => x * y,
        Binary::Div => x / y,
        Binary::Rem => x % y,
        Binary::Pow => x.powf(y),
        Binary::Less => truth(x < y),
        Binary::LessEqual => truth(x <= y),
        Binary::Greater => truth(x > y),
        Binary::GreaterEqual => truth(x >= y),
        Binary::Equal => truth(x == y),
        Binary::NotEqual => truth(x != y),
        Binary::And => truth(x != 0.0 && y != 0.0),
        Binary::Or => truth(x != 0.0 || y != 0.0),
        Binary::Atan2 => x.atan2(y),
        Binary::Min => x.min(y),
        Binary::Max => x.max(y),
        Binary::Step => truth(y >= x),
        Binary::Length2 => x.hypot(y),
    }
}

fn ternary(op: Ternary, x: f32, y: f32, z: f32) -> f32 {
    match op {
        Ternary::Select => {
            if x != 0.0 {
                y
            } else {
                z
            }
        }
        Ternary::Clamp => x.max(y).min(z),
        Ternary::Mix => x + (y - x) * z,
        Ternary::Smoothstep => {
            if y == x {
                return truth(z >= x);
            }
            let t = ((z - x) / (y - x)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        }
        Ternary::Length3 => Vec3::new(x, y, z).length(),
        Ternary::Noise => crate::noise::gradient(Vec3::new(x, y, z), 1, 0),
    }
}

// ─── Lexing ──────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    Number(f32),
    Name(String),
    /// An operator or punctuation, as written.
    Symbol(&'static str),
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(n) => write!(f, "number {n}"),
            Self::Name(n) => write!(f, "`{n}`"),
            Self::Symbol(s) => write!(f, "`{s}`"),
        }
    }
}

#[derive(Clone, Debug)]
struct Token {
    kind: Kind,
    column: usize,
}

const SYMBOLS: [&str; 22] = [
    "<=", ">=", "==", "!=", "&&", "||", "+", "-", "*", "/", "%", "^", "<", ">", "!", "(", ")", ",", "?", ":",
    // Single `&`, `|`, `=` are mistakes, named in the error below.
    "&", "|",
];

fn lex(source: &str) -> Result<Vec<Token>, FormulaError> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        let column = i + 1;
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(char::is_ascii_digit)) {
            let start = i;
            while chars.get(i).is_some_and(|c| c.is_ascii_digit() || *c == '.') {
                i += 1;
            }
            // An exponent: e, an optional sign, digits.
            if chars.get(i).is_some_and(|c| *c == 'e' || *c == 'E') {
                let mut j = i + 1;
                if chars.get(j).is_some_and(|c| *c == '+' || *c == '-') {
                    j += 1;
                }
                if chars.get(j).is_some_and(char::is_ascii_digit) {
                    i = j;
                    while chars.get(i).is_some_and(char::is_ascii_digit) {
                        i += 1;
                    }
                }
            }
            let text: String = chars[start..i].iter().collect();
            let Ok(number) = text.parse::<f32>() else {
                return Err(FormulaError::new(column, "`{0}` is not a number", &[&text]));
            };
            tokens.push(Token {
                kind: Kind::Number(number),
                column,
            });
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while chars.get(i).is_some_and(|c| c.is_alphanumeric() || *c == '_') {
                i += 1;
            }
            tokens.push(Token {
                kind: Kind::Name(chars[start..i].iter().collect()),
                column,
            });
        } else {
            let two: String = chars[i..chars.len().min(i + 2)].iter().collect();
            let Some(symbol) = SYMBOLS
                .iter()
                .find(|s| two.starts_with(**s))
                .copied()
                .filter(|s| *s != "&" && *s != "|")
            else {
                return Err(match c {
                    '&' => FormulaError::new(column, "write `&&` for “and”", &[]),
                    '|' => FormulaError::new(column, "write `||` for “or”", &[]),
                    '=' => FormulaError::new(column, "write `==` to compare", &[]),
                    _ => FormulaError::new(column, "unexpected `{0}`", &[&c.to_string()]),
                });
            };
            i += symbol.chars().count();
            tokens.push(Token {
                kind: Kind::Symbol(symbol),
                column,
            });
        }
    }
    Ok(tokens)
}

// ─── Parsing (straight to the program) ───────────────────────────────────────

struct Parser<'a> {
    tokens: &'a [Token],
    at: usize,
    /// The column just past the end (for "expected …" at the end).
    end: usize,
    variables: &'a [&'a str],
    ops: Vec<Op>,
    depth: usize,
}

impl Parser<'_> {
    fn peek_symbol(&self) -> Option<&'static str> {
        match self.tokens.get(self.at) {
            Some(Token {
                kind: Kind::Symbol(s), ..
            }) => Some(s),
            _ => None,
        }
    }

    fn column(&self) -> usize {
        self.tokens.get(self.at).map_or(self.end, |t| t.column)
    }

    fn error(&self, key: &'static str, args: &[&str]) -> FormulaError {
        FormulaError::new(self.column(), key, args)
    }

    fn expect(&mut self, symbol: &'static str) -> Result<(), FormulaError> {
        if self.peek_symbol() == Some(symbol) {
            self.at += 1;
            Ok(())
        } else {
            let found = self
                .tokens
                .get(self.at)
                .map_or_else(|| "the end".to_owned(), |t| t.kind.to_string());
            Err(self.error("expected `{0}`, found {1}", &[symbol, &found]))
        }
    }

    fn enter(&mut self) -> Result<(), FormulaError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.error("nested too deeply", &[]));
        }
        Ok(())
    }

    fn ternary(&mut self) -> Result<(), FormulaError> {
        self.enter()?;
        self.or()?;
        if self.peek_symbol() == Some("?") {
            self.at += 1;
            self.ternary()?;
            self.expect(":")?;
            self.ternary()?;
            self.ops.push(Op::Ternary(Ternary::Select));
        }
        self.depth -= 1;
        Ok(())
    }

    fn binary_level(
        &mut self,
        next: fn(&mut Self) -> Result<(), FormulaError>,
        table: &[(&str, Binary)],
    ) -> Result<(), FormulaError> {
        next(self)?;
        while let Some(op) = self
            .peek_symbol()
            .and_then(|s| table.iter().find(|(t, _)| *t == s).map(|(_, b)| *b))
        {
            self.at += 1;
            next(self)?;
            self.ops.push(Op::Binary(op));
        }
        Ok(())
    }

    fn or(&mut self) -> Result<(), FormulaError> {
        self.binary_level(Self::and, &[("||", Binary::Or)])
    }

    fn and(&mut self) -> Result<(), FormulaError> {
        self.binary_level(Self::comparison, &[("&&", Binary::And)])
    }

    fn comparison(&mut self) -> Result<(), FormulaError> {
        self.binary_level(
            Self::sum,
            &[
                ("<", Binary::Less),
                ("<=", Binary::LessEqual),
                (">", Binary::Greater),
                (">=", Binary::GreaterEqual),
                ("==", Binary::Equal),
                ("!=", Binary::NotEqual),
            ],
        )
    }

    fn sum(&mut self) -> Result<(), FormulaError> {
        self.binary_level(Self::product, &[("+", Binary::Add), ("-", Binary::Sub)])
    }

    fn product(&mut self) -> Result<(), FormulaError> {
        self.binary_level(
            Self::unary,
            &[("*", Binary::Mul), ("/", Binary::Div), ("%", Binary::Rem)],
        )
    }

    fn unary(&mut self) -> Result<(), FormulaError> {
        self.enter()?;
        match self.peek_symbol() {
            Some("-") => {
                self.at += 1;
                self.unary()?;
                self.ops.push(Op::Unary(Unary::Neg));
            }
            Some("!") => {
                self.at += 1;
                self.unary()?;
                self.ops.push(Op::Unary(Unary::Not));
            }
            _ => self.power()?,
        }
        self.depth -= 1;
        Ok(())
    }

    fn power(&mut self) -> Result<(), FormulaError> {
        self.atom()?;
        if self.peek_symbol() == Some("^") {
            self.at += 1;
            // Right to left, and `2 ^ -1` allowed.
            self.unary()?;
            self.ops.push(Op::Binary(Binary::Pow));
        }
        Ok(())
    }

    fn atom(&mut self) -> Result<(), FormulaError> {
        let Some(token) = self.tokens.get(self.at) else {
            return Err(self.error("the formula ends too soon", &[]));
        };
        let column = token.column;
        match &token.kind {
            Kind::Number(n) => {
                self.at += 1;
                self.ops.push(Op::Const(*n));
                Ok(())
            }
            Kind::Symbol("(") => {
                self.at += 1;
                self.ternary()?;
                self.expect(")")
            }
            Kind::Symbol(s) => Err(self.error("unexpected `{0}`", &[s])),
            Kind::Name(name) => {
                self.at += 1;
                if self.peek_symbol() == Some("(") {
                    self.at += 1;
                    return self.call(name, column);
                }
                if name == "pi" {
                    self.ops.push(Op::Const(std::f32::consts::PI));
                    return Ok(());
                }
                let Some(index) = self.variables.iter().position(|v| v == name) else {
                    let key = if FUNCTIONS.iter().any(|(f, _)| f == name) {
                        "`{0}` is a function: write `{0}(…)`"
                    } else {
                        "unknown name `{0}`"
                    };
                    return Err(FormulaError::new(column, key, &[name]));
                };
                self.ops.push(Op::Var(u16::try_from(index).unwrap_or(u16::MAX)));
                Ok(())
            }
        }
    }

    fn call(&mut self, name: &str, column: usize) -> Result<(), FormulaError> {
        let mut count = 0usize;
        if self.peek_symbol() != Some(")") {
            loop {
                self.ternary()?;
                count += 1;
                if self.peek_symbol() == Some(",") {
                    self.at += 1;
                } else {
                    break;
                }
            }
        }
        self.expect(")")?;
        let wrong = |key: &'static str| FormulaError::new(column, key, &[name, &count.to_string()]);
        let op = match name {
            "length" => match count {
                1 => Op::Unary(Unary::Length1),
                2 => Op::Binary(Binary::Length2),
                3 => Op::Ternary(Ternary::Length3),
                _ => return Err(wrong("`{0}` takes one to three values, not {1}")),
            },
            _ => {
                let Some(&(_, wanted)) = FUNCTIONS.iter().find(|(f, _)| *f == name) else {
                    return Err(FormulaError::new(column, "unknown function `{0}`", &[name]));
                };
                if count != wanted {
                    let keys = [
                        "`{0}` takes no values, not {1}",
                        "`{0}` takes one value, not {1}",
                        "`{0}` takes two values, not {1}",
                        "`{0}` takes three values, not {1}",
                    ];
                    return Err(wrong(keys.get(wanted).copied().unwrap_or(keys[0])));
                }
                match name {
                    "sin" => Op::Unary(Unary::Sin),
                    "cos" => Op::Unary(Unary::Cos),
                    "tan" => Op::Unary(Unary::Tan),
                    "asin" => Op::Unary(Unary::Asin),
                    "acos" => Op::Unary(Unary::Acos),
                    "atan" => Op::Unary(Unary::Atan),
                    "sqrt" => Op::Unary(Unary::Sqrt),
                    "abs" => Op::Unary(Unary::Abs),
                    "floor" => Op::Unary(Unary::Floor),
                    "ceil" => Op::Unary(Unary::Ceil),
                    "round" => Op::Unary(Unary::Round),
                    "fract" => Op::Unary(Unary::Fract),
                    "sign" => Op::Unary(Unary::Sign),
                    "exp" => Op::Unary(Unary::Exp),
                    "log" => Op::Unary(Unary::Log),
                    "atan2" => Op::Binary(Binary::Atan2),
                    "min" => Op::Binary(Binary::Min),
                    "max" => Op::Binary(Binary::Max),
                    "step" => Op::Binary(Binary::Step),
                    "clamp" => Op::Ternary(Ternary::Clamp),
                    "mix" => Op::Ternary(Ternary::Mix),
                    "smoothstep" => Op::Ternary(Ternary::Smoothstep),
                    _ => Op::Ternary(Ternary::Noise),
                }
            }
        };
        self.ops.push(op);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VARS: [&str; 3] = ["x", "y", "t"];

    fn eval(source: &str, values: [f32; 3]) -> f32 {
        let program = Program::compile(source, &VARS).unwrap_or_else(|e| panic!("{source}: {e}"));
        program.run(&values, &mut Vec::new())
    }

    fn error(source: &str) -> FormulaError {
        let error = Program::compile(source, &VARS).expect_err(source);
        assert!(ERROR_KEYS.contains(&error.key), "{} is listed", error.key);
        error
    }

    #[test]
    fn arithmetic_follows_the_usual_order() {
        assert_eq!(eval("1 + 2 * 3", [0.0; 3]), 7.0);
        assert_eq!(eval("(1 + 2) * 3", [0.0; 3]), 9.0);
        assert_eq!(eval("10 - 4 - 3", [0.0; 3]), 3.0, "left to right");
        assert_eq!(eval("2 ^ 3 ^ 2", [0.0; 3]), 512.0, "power right to left");
        assert_eq!(eval("-2 ^ 2", [0.0; 3]), -4.0, "minus after power");
        assert_eq!(eval("2 ^ -1", [0.0; 3]), 0.5);
        assert_eq!(eval("7 % 4", [0.0; 3]), 3.0);
        assert_eq!(eval("1.5e2 + .5", [0.0; 3]), 150.5);
        assert_eq!(eval("x * y + t", [2.0, 3.0, 4.0]), 10.0);
        assert!((eval("pi", [0.0; 3]) - std::f32::consts::PI).abs() < 1e-6);
    }

    #[test]
    fn comparisons_and_logic_give_one_or_zero() {
        assert_eq!(eval("x < y", [1.0, 2.0, 0.0]), 1.0);
        assert_eq!(eval("x >= y", [1.0, 2.0, 0.0]), 0.0);
        assert_eq!(eval("x == 1 && y != 1", [1.0, 2.0, 0.0]), 1.0);
        assert_eq!(eval("x > 5 || !y", [1.0, 0.0, 0.0]), 1.0);
        assert_eq!(eval("x > 0 ? 10 : 20", [1.0, 0.0, 0.0]), 10.0);
        assert_eq!(eval("x > 0 ? 10 : y > 0 ? 20 : 30", [-1.0, -1.0, 0.0]), 30.0);
        assert_eq!(eval("1 + 1 < 3", [0.0; 3]), 1.0, "sums before comparisons");
    }

    #[test]
    fn every_function_matches_its_definition() {
        let close = |source: &str, want: f32| {
            let got = eval(source, [0.5, 2.0, 0.0]);
            assert!((got - want).abs() < 1e-5, "{source}: {got} ≠ {want}");
        };
        close("sin(x)", 0.5f32.sin());
        close("cos(x)", 0.5f32.cos());
        close("tan(x)", 0.5f32.tan());
        close("asin(x)", 0.5f32.asin());
        close("acos(x)", 0.5f32.acos());
        close("atan(x)", 0.5f32.atan());
        close("atan2(x, y)", 0.5f32.atan2(2.0));
        close("sqrt(y)", 2.0f32.sqrt());
        close("abs(-y)", 2.0);
        close("floor(-x)", -1.0);
        close("ceil(x)", 1.0);
        close("round(x + 1)", 2.0);
        close("fract(y + x)", 0.5);
        close("sign(-y)", -1.0);
        close("sign(0)", 0.0);
        close("exp(x)", 0.5f32.exp());
        close("log(y)", 2.0f32.ln());
        close("min(x, y)", 0.5);
        close("max(x, y)", 2.0);
        close("clamp(5, x, y)", 2.0);
        close("mix(0, 10, x)", 5.0);
        close("step(1, y)", 1.0);
        close("step(3, y)", 0.0);
        close("smoothstep(0, 1, x)", 0.5);
        close("smoothstep(1, 1, y)", 1.0);
        close("length(-x)", 0.5);
        close("length(3, 4)", 5.0);
        close("length(2, 3, 6)", 7.0);
        let n = eval("noise(x, y, 3)", [0.5, 2.0, 0.0]);
        assert!((0.0..=1.0).contains(&n));
    }

    #[test]
    fn impossible_results_become_zero() {
        for source in [
            "1 / 0",
            "sqrt(-1)",
            "log(0)",
            "0 / 0",
            "x % 0",
            "asin(2)",
            "10 ^ 100",
            "exp(1000)",
        ] {
            assert_eq!(eval(source, [1.0; 3]), 0.0, "{source}");
        }
        assert_eq!(eval("1 / 0 + 3", [0.0; 3]), 3.0, "each step on its own");
    }

    #[test]
    fn errors_name_what_and_where() {
        assert_eq!(error("x + tme").column, 5);
        assert_eq!(error("x + tme").message(), "unknown name `tme`");
        assert_eq!(error("sin(x, y)").message(), "`sin` takes one value, not 2");
        assert_eq!(error("clamp(x)").column, 1);
        assert_eq!(error("length()").message(), "`length` takes one to three values, not 0");
        assert_eq!(error("foo(1)").message(), "unknown function `foo`");
        assert_eq!(error("sin + 1").message(), "`sin` is a function: write `sin(…)`");
        let end = error("(x + 1");
        assert_eq!((end.column, end.message().as_str()), (7, "expected `)`, found the end"));
        assert_eq!(error("x +").message(), "the formula ends too soon");
        assert_eq!(error("x y").message(), "unexpected `y`");
        assert_eq!(error("x = 1").message(), "write `==` to compare");
        assert_eq!(error("x & y").message(), "write `&&` for “and”");
        assert_eq!(error("x $ y").column, 3);
        assert_eq!(error("1.2.3").message(), "`1.2.3` is not a number");
        assert_eq!(error("").message(), "the formula ends too soon");
        assert_eq!(error("x ? 1").message(), "expected `:`, found the end");
        let long = "1+".repeat(600) + "1";
        assert!(error(&long).message().starts_with("longer than"));
        let deep = "(".repeat(100) + "1" + &")".repeat(100);
        assert_eq!(error(&deep).message(), "nested too deeply");
        assert_eq!(error("é + ü").message(), "unknown name `é`", "columns count characters");
        assert_eq!(error("é + ü").column, 1);
        assert_eq!(error("1 + ü").column, 5);
    }

    #[test]
    fn running_reuses_its_stack() {
        let program = Program::compile("mix(x, y, smoothstep(0, 1, t)) + max(x, min(y, t)) * 2", &VARS).unwrap();
        let mut stack = Vec::new();
        let first = program.run(&[1.0, 2.0, 0.5], &mut stack);
        let capacity = stack.capacity();
        assert!(capacity >= program.depth);
        for i in 0..100u8 {
            let t = f32::from(i) / 100.0;
            let _ = program.run(&[1.0, 2.0, t], &mut stack);
            assert_eq!(stack.capacity(), capacity, "no new memory");
        }
        assert_eq!(first, program.run(&[1.0, 2.0, 0.5], &mut stack));
        assert_eq!(program.variable_count(), 3);
        assert!(program.uses(0) && program.uses(2) && !Program::compile("y", &VARS).unwrap().uses(0));
    }

    #[test]
    fn a_kept_formula_compares_by_its_text() {
        let a = Formula::new("x + 1", &VARS);
        let b = Formula::new("x + 1", &VARS);
        assert_eq!(a, b);
        assert_eq!(a.run(&[2.0], &mut Vec::new()), 3.0);
        let broken = Formula::new("x +", &VARS);
        assert!(broken.error().is_some() && broken.program().is_err());
        assert_eq!(broken.run(&[2.0], &mut Vec::new()), 0.0);
        assert_eq!(broken.source(), "x +");
    }
}
