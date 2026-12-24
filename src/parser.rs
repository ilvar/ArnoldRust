use crate::CompileError;

type Result<T, E = CompileError> = std::result::Result<T, E>;

pub(crate) struct Method<'a> {
    pub(crate) line: usize,
    pub(crate) name: Option<&'a str>,
    pub(crate) params: Vec<&'a str>,
    pub(crate) returns_value: bool,
    pub(crate) body: Vec<Statement<'a>>,
}

pub(crate) struct Statement<'a> {
    pub(crate) line: usize,
    pub(crate) kind: Kind<'a>,
}

pub(crate) enum Kind<'a> {
    Declare(&'a str, Operand<'a>),
    Assign(&'a str, Operand<'a>, Vec<(Op, Operand<'a>)>),
    PrintInt(Operand<'a>),
    PrintText(&'a str),
    If(Operand<'a>, Vec<Statement<'a>>, Vec<Statement<'a>>),
    While(Operand<'a>, Vec<Statement<'a>>),
    Call(Option<&'a str>, &'a str, Vec<Operand<'a>>),
    Read(&'a str),
    Return(Option<Operand<'a>>),
}

#[derive(Clone, Copy)]
pub(crate) enum Operand<'a> {
    Number(i32),
    Variable(&'a str),
}

#[derive(Clone, Copy)]
pub(crate) enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Gt,
    Or,
    And,
}

const MAIN: &str = "IT'S SHOWTIME";
const END_MAIN: &str = "YOU HAVE BEEN TERMINATED";
const METHOD: &str = "LISTEN TO ME VERY CAREFULLY";
const PARAMETER: &str = "I NEED YOUR CLOTHES YOUR BOOTS AND YOUR MOTORCYCLE";
const RETURNS_VALUE: &str = "GIVE THESE PEOPLE AIR";
const END_METHOD: &str = "HASTA LA VISTA, BABY";
const ELSE: &str = "BULLSHIT";
const END_IF: &str = "YOU HAVE NO RESPECT FOR LOGIC";
const END_WHILE: &str = "CHILL";
const END_ASSIGN: &str = "ENOUGH TALK";
const CALL: &str = "DO IT NOW";
const CALL_DESTINATION: &str = "GET YOUR ASS TO MARS";
const READ: &str =
    "I WANT TO ASK YOU A BUNCH OF QUESTIONS AND I WANT TO HAVE THEM ANSWERED IMMEDIATELY";
const LAYOUT: [char; 4] = [' ', '\t', '\r', '\n'];
const OPERATIONS: [(&str, Op); 9] = [
    ("GET UP", Op::Add),
    ("GET DOWN", Op::Sub),
    ("YOU'RE FIRED", Op::Mul),
    ("HE HAD TO SPLIT", Op::Div),
    ("I LET HIM GO", Op::Rem),
    ("YOU ARE NOT YOU YOU ARE ME", Op::Eq),
    ("LET OFF SOME STEAM BENNET", Op::Gt),
    ("CONSIDER THAT A DIVORCE", Op::Or),
    ("KNOCK KNOCK", Op::And),
];

pub(crate) fn parse(source: &str) -> Result<Vec<Method<'_>>> {
    let mut parser = Parser {
        rest: source,
        line: 1,
    };
    parser.skip_layout();
    let mut methods = Vec::new();
    while !parser.rest.is_empty() {
        methods.push(parser.method()?);
    }
    Ok(methods)
}

struct Parser<'a> {
    rest: &'a str,
    line: usize,
}

impl<'a> Parser<'a> {
    fn error(&self, message: impl Into<String>) -> CompileError {
        CompileError::at(self.line, message)
    }

    fn advance_to(&mut self, rest: &'a str) {
        self.line += self.rest[..self.rest.len() - rest.len()]
            .bytes()
            .filter(|&b| b == b'\n')
            .count();
        self.rest = rest;
    }

    fn skip_layout(&mut self) {
        self.advance_to(self.rest.trim_start_matches(LAYOUT));
    }

    fn after(&self, keyword: &str) -> Option<&'a str> {
        self.rest
            .strip_prefix(keyword)
            .filter(|rest| rest.is_empty() || rest.starts_with(LAYOUT))
    }

    fn eat(&mut self, keyword: &str) -> bool {
        if let Some(rest) = self.after(keyword) {
            self.rest = rest;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, keyword: &str) -> Result<()> {
        if self.eat(keyword) {
            Ok(())
        } else {
            Err(self.error(format!("expected {keyword}")))
        }
    }

    fn finish_line(&mut self) -> Result<()> {
        let rest = self.rest.trim_start_matches([' ', '\t', '\r']);
        if rest.is_empty() || rest.starts_with('\n') {
            self.advance_to(rest.trim_start_matches(LAYOUT));
            Ok(())
        } else {
            Err(self.error("expected end of line"))
        }
    }

    fn expect_line(&mut self, keyword: &str) -> Result<()> {
        self.expect(keyword)?;
        self.finish_line()
    }

    fn start_argument(&mut self) -> bool {
        let rest = self.rest.trim_start_matches([' ', '\t']);
        if rest.len() == self.rest.len() || rest.is_empty() || rest.starts_with(['\r', '\n']) {
            return false;
        }
        self.rest = rest;
        true
    }

    fn expect_argument(&mut self) -> Result<()> {
        if self.start_argument() {
            Ok(())
        } else {
            Err(self.error("expected an argument"))
        }
    }

    fn word(&mut self) -> &'a str {
        let end = self.rest.find(LAYOUT).unwrap_or(self.rest.len());
        let (word, rest) = self.rest.split_at(end);
        self.rest = rest;
        word
    }

    fn identifier_argument(&mut self) -> Result<&'a str> {
        self.expect_argument()?;
        self.identifier()
    }

    fn identifier(&mut self) -> Result<&'a str> {
        let word = self.word();
        if is_identifier(word) {
            Ok(word)
        } else {
            Err(self.error(format!("invalid identifier {word:?}")))
        }
    }

    fn operand(&mut self) -> Result<Operand<'a>> {
        if self.eat("@NO PROBLEMO") {
            return Ok(Operand::Number(1));
        }
        if self.eat("@I LIED") {
            return Ok(Operand::Number(0));
        }
        let word = self.word();
        if is_identifier(word) {
            return Ok(Operand::Variable(word));
        }
        let digits = word.strip_prefix('-').unwrap_or(word);
        if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
            word.parse()
                .map(Operand::Number)
                .map_err(|_| self.error(format!("integer out of range: {word:?}")))
        } else {
            Err(self.error(format!("invalid operand {word:?}")))
        }
    }

    fn operand_line(&mut self) -> Result<Operand<'a>> {
        self.expect_argument()?;
        let value = self.operand()?;
        self.finish_line()?;
        Ok(value)
    }

    fn method(&mut self) -> Result<Method<'a>> {
        let line = self.line;
        let mut params = Vec::new();
        let (name, returns_value, end) = if self.eat(MAIN) {
            self.finish_line()?;
            (None, false, END_MAIN)
        } else {
            if !self.eat(METHOD) {
                return Err(self.error(format!("expected {MAIN} or {METHOD}")));
            }
            let name = self.identifier_argument()?;
            self.finish_line()?;
            while self.eat(PARAMETER) {
                params.push(self.identifier_argument()?);
                self.finish_line()?;
            }
            let returns_value = self.eat(RETURNS_VALUE);
            if returns_value {
                self.finish_line()?;
            }
            (Some(name), returns_value, END_METHOD)
        };
        let body = self.block(end, None)?;
        self.expect_line(end)?;
        Ok(Method {
            line,
            name,
            params,
            returns_value,
            body,
        })
    }

    fn block(&mut self, end: &str, alternate: Option<&str>) -> Result<Vec<Statement<'a>>> {
        let mut statements = Vec::new();
        while self.after(end).is_none() && !alternate.is_some_and(|key| self.after(key).is_some()) {
            if self.rest.is_empty() {
                return Err(self.error(format!("expected {end}, found end of file")));
            }
            statements.push(self.statement()?);
        }
        Ok(statements)
    }

    fn statement(&mut self) -> Result<Statement<'a>> {
        let line = self.line;
        let kind = if self.eat("HEY CHRISTMAS TREE") {
            let name = self.identifier_argument()?;
            self.finish_line()?;
            self.expect("YOU SET US UP")?;
            Kind::Declare(name, self.operand_line()?)
        } else if self.eat("GET TO THE CHOPPER") {
            self.assignment()?
        } else if self.eat("TALK TO THE HAND") {
            self.print()?
        } else if self.eat("BECAUSE I'M GOING TO SAY PLEASE") {
            let condition = self.operand_line()?;
            let yes = self.block(END_IF, Some(ELSE))?;
            let no = if self.eat(ELSE) {
                self.finish_line()?;
                self.block(END_IF, None)?
            } else {
                Vec::new()
            };
            self.expect_line(END_IF)?;
            Kind::If(condition, yes, no)
        } else if self.eat("STICK AROUND") {
            let condition = self.operand_line()?;
            let body = self.block(END_WHILE, None)?;
            self.expect_line(END_WHILE)?;
            Kind::While(condition, body)
        } else if self.eat(CALL_DESTINATION) {
            let destination = self.identifier_argument()?;
            self.finish_line()?;
            self.expect(CALL)?;
            self.call(Some(destination))?
        } else if self.eat(CALL) {
            self.call(None)?
        } else if self.eat("I'LL BE BACK") {
            let value = self.start_argument().then(|| self.operand()).transpose()?;
            self.finish_line()?;
            Kind::Return(value)
        } else {
            let text = self.rest.split('\n').next().unwrap_or_default();
            return Err(self.error(format!("unexpected instruction {text:?}")));
        };
        Ok(Statement { line, kind })
    }

    fn assignment(&mut self) -> Result<Kind<'a>> {
        let name = self.identifier_argument()?;
        self.finish_line()?;
        self.expect("HERE IS MY INVITATION")?;
        let value = self.operand_line()?;
        let mut operations = Vec::new();
        while !self.eat(END_ASSIGN) {
            let op = OPERATIONS
                .iter()
                .find_map(|&(key, op)| self.eat(key).then_some(op))
                .ok_or_else(|| self.error(format!("expected an operation or {END_ASSIGN}")))?;
            operations.push((op, self.operand_line()?));
        }
        self.finish_line()?;
        Ok(Kind::Assign(name, value, operations))
    }

    fn print(&mut self) -> Result<Kind<'a>> {
        self.expect_argument()?;
        let kind = if let Some(text) = self.rest.strip_prefix('"') {
            let end = text
                .find(['"', '\\'])
                .ok_or_else(|| self.error("unterminated string literal"))?;
            self.advance_to(&text[end..]);
            self.rest = self
                .rest
                .strip_prefix('"')
                .ok_or_else(|| self.error("backslashes are not allowed in string literals"))?;
            Kind::PrintText(&text[..end])
        } else {
            Kind::PrintInt(self.operand()?)
        };
        self.finish_line()?;
        Ok(kind)
    }

    fn call(&mut self, destination: Option<&'a str>) -> Result<Kind<'a>> {
        let line = self.line;
        if self.start_argument() {
            let name = self.identifier()?;
            let mut args = Vec::new();
            while self.start_argument() {
                args.push(self.operand()?);
            }
            self.finish_line()?;
            Ok(Kind::Call(destination, name, args))
        } else {
            self.finish_line()?;
            self.expect_line(READ)?;
            let destination = destination.ok_or_else(|| {
                CompileError::at(line, format!("integer input requires {CALL_DESTINATION}"))
            })?;
            Ok(Kind::Read(destination))
        }
    }
}

fn is_identifier(word: &str) -> bool {
    let mut bytes = word.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphabetic())
        && bytes.all(|b| b.is_ascii_alphanumeric())
}
