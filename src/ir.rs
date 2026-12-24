use crate::parser::{self, Kind, Op, Operand};
use crate::CompileError;
use std::collections::{hash_map::Entry, HashMap};

pub(crate) struct Method<'a> {
    pub(crate) name: Option<&'a str>,
    pub(crate) arity: usize,
    pub(crate) slots: usize,
    pub(crate) returns_value: bool,
    pub(crate) body: Vec<Statement<'a>>,
}

#[derive(Clone, Copy)]
pub(crate) enum Value {
    Number(i32),
    Variable(usize),
}

pub(crate) enum Statement<'a> {
    Assign(usize, Value, Vec<(Op, Value)>),
    PrintInt(Value),
    PrintText(&'a str),
    If(Value, Vec<Statement<'a>>, Vec<Statement<'a>>),
    While(Value, Vec<Statement<'a>>),
    Call(Option<usize>, usize, Vec<Value>),
    Read(usize),
    Return(Option<Value>),
}

type Result<T, E = CompileError> = std::result::Result<T, E>;

pub(crate) fn lower<'a>(methods: &[parser::Method<'a>]) -> Result<Vec<Method<'a>>> {
    let mut method_indices = HashMap::new();
    let mut main = false;
    for (index, method) in methods.iter().enumerate() {
        if let Some(name) = method.name {
            if method_indices.insert(name, index).is_some() {
                return Err(CompileError::at(
                    method.line,
                    format!("duplicate method {name}"),
                ));
            }
        } else if std::mem::replace(&mut main, true) {
            return Err(CompileError::at(method.line, "duplicate IT'S SHOWTIME"));
        }
    }
    if !main {
        return Err(CompileError::at(1, "missing IT'S SHOWTIME"));
    }

    let mut lowered = Vec::with_capacity(methods.len());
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
            body.push(Statement::Return(
                method.returns_value.then_some(Value::Number(1)),
            ));
        }
        lowered.push(Method {
            name: method.name,
            arity: method.params.len(),
            slots: function.variables.len(),
            returns_value: method.returns_value,
            body,
        });
    }
    Ok(lowered)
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
            Entry::Occupied(_) => Err(CompileError::at(line, format!("duplicate variable {name}"))),
        }
    }

    fn variable(&self, name: &str, line: usize) -> Result<usize> {
        self.variables
            .get(name)
            .copied()
            .ok_or_else(|| CompileError::at(line, format!("variable {name} has not been declared")))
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
                    return Err(CompileError::at(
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
        let statement = match &statement.kind {
            Kind::Declare(name, value) => {
                let value = self.operand(*value, line)?;
                let slot = self.declare(name, line)?;
                self.initialize(slot);
                Statement::Assign(slot, value, Vec::new())
            }
            Kind::Assign(name, first, operations) => {
                let slot = self.variable(name, line)?;
                let first = self.operand(*first, line)?;
                let operations = operations
                    .iter()
                    .map(|&(op, rhs)| Ok((op, self.operand(rhs, line)?)))
                    .collect::<Result<_>>()?;
                self.initialize(slot);
                Statement::Assign(slot, first, operations)
            }
            Kind::PrintInt(value) => Statement::PrintInt(self.operand(*value, line)?),
            Kind::PrintText(text) => Statement::PrintText(text),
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
                return Ok((Statement::If(test, yes, no), yes_falls || no_falls));
            }
            Kind::While(test, body) => {
                let test = self.operand(*test, line)?;
                let entry = self.initialized.clone();
                let (body, _) = self.block(body)?;
                self.initialized = entry;
                Statement::While(test, body)
            }
            Kind::Call(dest, name, args) => {
                let &index = self.method_indices.get(name).ok_or_else(|| {
                    CompileError::at(line, format!("method {name} has not been declared"))
                })?;
                let method = &self.methods[index];
                if args.len() != method.params.len() {
                    return Err(CompileError::at(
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
                        return Err(CompileError::at(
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
                Statement::Call(slot, index, args)
            }
            Kind::Read(dest) => {
                let slot = self.variable(dest, line)?;
                self.initialize(slot);
                Statement::Read(slot)
            }
            Kind::Return(value) => {
                let value = match (self.returns_value, value) {
                    (false, None) => None,
                    (true, Some(value)) => Some(self.operand(*value, line)?),
                    (true, None) => {
                        return Err(CompileError::at(line, "integer method must return a value"));
                    }
                    (false, Some(_)) => {
                        return Err(CompileError::at(line, "void method cannot return a value"));
                    }
                };
                return Ok((Statement::Return(value), false));
            }
        };
        Ok((statement, true))
    }
}
