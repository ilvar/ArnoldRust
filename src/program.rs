use crate::parser::{self, Kind, Op, Operand};
use crate::Error;
use std::collections::{hash_map::Entry, HashMap};

pub(crate) struct Method<'a> {
    pub(crate) slots: usize,
    pub(crate) body: Vec<Statement<'a>>,
}

#[derive(Clone, Copy)]
pub(crate) enum Value {
    Number(i32),
    Variable(usize),
}

pub(crate) struct Statement<'a> {
    pub(crate) line: usize,
    pub(crate) kind: Instruction<'a>,
}

pub(crate) enum Instruction<'a> {
    Assign(usize, Value, Vec<(Op, Value)>),
    PrintInt(Value),
    PrintText(&'a str),
    If(Value, Vec<Statement<'a>>, Vec<Statement<'a>>),
    While(Value, Vec<Statement<'a>>),
    Call(Option<usize>, usize, Vec<Value>),
    Read(usize),
    Return(Option<Value>),
}

type Result<T, E = Error> = std::result::Result<T, E>;

pub(crate) fn resolve<'a>(methods: &[parser::Method<'a>]) -> Result<(usize, Vec<Method<'a>>)> {
    let mut method_indices = HashMap::new();
    let mut main = None;
    for (index, method) in methods.iter().enumerate() {
        if let Some(name) = method.name {
            if method_indices.insert(name, index).is_some() {
                return Err(Error::at(method.line, format!("duplicate method {name}")));
            }
        } else if main.replace(index).is_some() {
            return Err(Error::at(method.line, "duplicate IT'S SHOWTIME"));
        }
    }
    let main = main.ok_or_else(|| Error::at(1, "missing IT'S SHOWTIME"))?;

    let mut resolved = Vec::with_capacity(methods.len());
    for method in methods {
        let mut function = Function {
            methods,
            method_indices: &method_indices,
            variables: HashMap::new(),
            initialized: Vec::new(),
            returns_value: method.returns_value,
        };
        for &param in &method.params {
            let slot = function.declare(param, method.line)?;
            function.initialize(slot);
        }
        let (mut body, falls_through) = function.block(&method.body)?;
        if falls_through {
            body.push(Statement {
                line: method.line,
                kind: Instruction::Return(method.returns_value.then_some(Value::Number(1))),
            });
        }
        resolved.push(Method {
            slots: function.variables.len(),
            body,
        });
    }
    Ok((main, resolved))
}

struct Function<'a, 'b> {
    methods: &'b [parser::Method<'a>],
    method_indices: &'b HashMap<&'a str, usize>,
    variables: HashMap<&'a str, usize>,
    initialized: Vec<bool>,
    returns_value: bool,
}

impl<'a> Function<'a, '_> {
    fn declare(&mut self, name: &'a str, line: usize) -> Result<usize> {
        let slot = self.variables.len();
        match self.variables.entry(name) {
            Entry::Vacant(entry) => {
                entry.insert(slot);
                Ok(slot)
            }
            Entry::Occupied(_) => Err(Error::at(line, format!("duplicate variable {name}"))),
        }
    }

    fn variable(&self, name: &str, line: usize) -> Result<usize> {
        self.variables
            .get(name)
            .copied()
            .ok_or_else(|| Error::at(line, format!("variable {name} has not been declared")))
    }

    fn initialize(&mut self, slot: usize) {
        if self.initialized.len() <= slot {
            self.initialized.resize(slot + 1, false);
        }
        self.initialized[slot] = true;
    }

    fn operand(&self, value: Operand<'_>, line: usize) -> Result<Value> {
        match value {
            Operand::Number(n) => Ok(Value::Number(n)),
            Operand::Variable(name) => {
                let slot = self.variable(name, line)?;
                if self.initialized.get(slot) != Some(&true) {
                    return Err(Error::at(
                        line,
                        format!("variable {name} may be uninitialized"),
                    ));
                }
                Ok(Value::Variable(slot))
            }
        }
    }

    fn block(
        &mut self,
        statements: &[parser::Statement<'a>],
    ) -> Result<(Vec<Statement<'a>>, bool)> {
        let mut body = Vec::with_capacity(statements.len());
        let mut falls_through = true;
        for statement in statements {
            let (statement, next_falls) = self.statement(statement)?;
            body.push(statement);
            falls_through &= next_falls;
        }
        Ok((body, falls_through))
    }

    fn statement(&mut self, statement: &parser::Statement<'a>) -> Result<(Statement<'a>, bool)> {
        let line = statement.line;
        let (kind, falls_through) = match &statement.kind {
            Kind::Declare(name, value) => {
                let value = self.operand(*value, line)?;
                let slot = self.declare(name, line)?;
                self.initialize(slot);
                (Instruction::Assign(slot, value, Vec::new()), true)
            }
            Kind::Assign(name, first, operations) => {
                let slot = self.variable(name, line)?;
                let first = self.operand(*first, line)?;
                let operations = operations
                    .iter()
                    .map(|&(op, rhs)| Ok((op, self.operand(rhs, line)?)))
                    .collect::<Result<_>>()?;
                self.initialize(slot);
                (Instruction::Assign(slot, first, operations), true)
            }
            Kind::PrintInt(value) => (Instruction::PrintInt(self.operand(*value, line)?), true),
            Kind::PrintText(text) => (Instruction::PrintText(text), true),
            Kind::If(test, yes, no) => {
                let test = self.operand(*test, line)?;
                let entry = self.initialized.clone();
                let (yes, yes_falls) = self.block(yes)?;
                let yes_initialized = std::mem::replace(&mut self.initialized, entry);
                let (no, no_falls) = self.block(no)?;
                if !no_falls {
                    self.initialized = yes_initialized;
                } else if yes_falls {
                    for (slot, initialized) in self.initialized.iter_mut().enumerate() {
                        *initialized &= yes_initialized.get(slot) == Some(&true);
                    }
                }
                (Instruction::If(test, yes, no), yes_falls || no_falls)
            }
            Kind::While(test, body) => {
                let test = self.operand(*test, line)?;
                let entry = self.initialized.clone();
                let (body, _) = self.block(body)?;
                self.initialized = entry;
                (Instruction::While(test, body), true)
            }
            Kind::Call(dest, name, args) => {
                let &index = self.method_indices.get(name).ok_or_else(|| {
                    Error::at(line, format!("method {name} has not been declared"))
                })?;
                let method = &self.methods[index];
                if args.len() != method.params.len() {
                    return Err(Error::at(
                        line,
                        format!(
                            "method {name} expects {} arguments, got {}",
                            method.params.len(),
                            args.len()
                        ),
                    ));
                }
                let slot = if let Some(dest) = dest {
                    if !method.returns_value {
                        return Err(Error::at(
                            line,
                            format!("method {name} does not return a value"),
                        ));
                    }
                    Some(self.variable(dest, line)?)
                } else {
                    None
                };
                let args = args
                    .iter()
                    .map(|&operand| self.operand(operand, line))
                    .collect::<Result<_>>()?;
                if let Some(slot) = slot {
                    self.initialize(slot);
                }
                (Instruction::Call(slot, index, args), true)
            }
            Kind::Read(dest) => {
                let slot = self.variable(dest, line)?;
                self.initialize(slot);
                (Instruction::Read(slot), true)
            }
            Kind::Return(value) => {
                let value = match (self.returns_value, value) {
                    (false, None) => None,
                    (true, Some(value)) => Some(self.operand(*value, line)?),
                    (true, None) => {
                        return Err(Error::at(line, "integer method must return a value"));
                    }
                    (false, Some(_)) => {
                        return Err(Error::at(line, "void method cannot return a value"));
                    }
                };
                (Instruction::Return(value), false)
            }
        };
        Ok((Statement { line, kind }, falls_through))
    }
}
