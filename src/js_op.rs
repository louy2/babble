use std::{
    convert::Infallible,
    fmt::{self, Display, Formatter, Write},
    str::FromStr,
};

use egg::Symbol;

use crate::{
    ast_node::{Arity, AstNode, Expr, Precedence, Printable, Printer},
    learn::LibId,
    teachable::{BindingExpr, DeBruijnIndex, Teachable},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum JsOp {
    /// Function application
    Apply,
    /// De Bruijn index
    Var(DeBruijnIndex),
    /// Library variable
    LibVar(LibId),
    /// Lambda abstraction
    Lambda,
    /// Library binding
    Lib(LibId),
    
    /// List of expressions (required for Teachable)
    List,

    /// JS Literals and Identifiers
    Literal(Symbol),
    Identifier(Symbol),
    
    /// Operators
    Binary(Symbol),
    Unary(Symbol),
    
    /// Control structures
    Block,
    If,
    While,
    Return,
    
    /// Variable declaration (let/const/var)
    /// Modeled as: Decl(name, value) where name is a Symbol? 
    /// Or maybe just use Let for scoping?
    /// For now, let's stick to simple constructs. 
    /// Variable declaration in JS usually introduces scope. 
    /// In Babble/Lambda calculus, scope is introduced by Lambda/Let.
    /// We might map `let x = v; body` to `(lambda (x) body) v` (Apply(Lambda, v)).
    /// So we might not need a specific Decl op if we convert to lambda.
    /// But if we want to preserve structure, maybe `VarDecl(Symbol)`.
    VarDecl(Symbol), 
}

impl Arity for JsOp {
    fn min_arity(&self) -> usize {
        match self {
            Self::Var(_) | Self::LibVar(_) | Self::Literal(_) | Self::Identifier(_) => 0,
            Self::Return => 0,
            Self::Unary(_) | Self::Lambda | Self::VarDecl(_) => 1,
            Self::Apply | Self::Lib(_) | Self::Binary(_) | Self::While => 2,
            Self::If => 2, // If(cond, then, [else])
            Self::List | Self::Block => 0,
        }
    }

    fn max_arity(&self) -> Option<usize> {
        match self {
            Self::List | Self::Block => None,
            Self::If => Some(3),
            Self::Return => Some(1),
            _ => Some(self.min_arity()),
        }
    }
}

impl Display for JsOp {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Apply => write!(f, "@"),
            Self::Lambda => write!(f, "λ"),
            Self::List => write!(f, "list"),
            Self::Lib(id) => write!(f, "lib {}", id),
            Self::LibVar(id) => write!(f, "l{}", id),
            Self::Var(idx) => write!(f, "${}", idx.0),
            Self::Literal(s) => write!(f, "{}", s),
            Self::Identifier(s) => write!(f, "{}", s),
            Self::Binary(op) => write!(f, "{}", op),
            Self::Unary(op) => write!(f, "{}", op),
            Self::Block => write!(f, "block"),
            Self::If => write!(f, "if"),
            Self::While => write!(f, "while"),
            Self::Return => write!(f, "return"),
            Self::VarDecl(s) => write!(f, "var {}", s),
        }
    }
}

impl FromStr for JsOp {
    type Err = Infallible;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        // This is a rough implementation for compatibility
        let op = match input {
            "@" | "apply" => Self::Apply,
            "λ" | "lambda" => Self::Lambda,
            "list" => Self::List,
            "block" => Self::Block,
            "if" => Self::If,
            "while" => Self::While,
            "return" => Self::Return,
            s if s.starts_with("lib ") => {
                 let id = s.strip_prefix("lib ").unwrap().parse().unwrap(); // risky unwrap
                 Self::Lib(id)
            },
            s if s.starts_with("l") && s[1..].chars().all(char::is_numeric) => {
                let id = s[1..].parse().unwrap();
                Self::LibVar(id)
            },
            s if s.starts_with("$") => {
                 let idx = s[1..].parse().unwrap();
                 Self::Var(DeBruijnIndex(idx))
            },
            // Fallback for symbols
            s => Self::Identifier(s.into()), 
        };
        Ok(op)
    }
}

impl Teachable for JsOp {
    fn from_binding_expr<T>(binding_expr: BindingExpr<T>) -> AstNode<Self, T> {
        match binding_expr {
            BindingExpr::Lambda(body) => AstNode::new(Self::Lambda, [body]),
            BindingExpr::Apply(fun, arg) => AstNode::new(Self::Apply, [fun, arg]),
            BindingExpr::Var(index) => AstNode::leaf(Self::Var(index)),
            BindingExpr::Lib(ix, bound_value, body) => {
                AstNode::new(Self::Lib(ix), [bound_value, body])
            }
            BindingExpr::LibVar(ix) => AstNode::new(Self::LibVar(ix), []),
        }
    }

    fn as_binding_expr<T>(node: &AstNode<Self, T>) -> Option<BindingExpr<&T>> {
        let binding_expr = match node.as_parts() {
            (Self::Lambda, [body]) => BindingExpr::Lambda(body),
            (Self::Apply, [fun, arg]) => BindingExpr::Apply(fun, arg),
            (Self::Var(index), []) => BindingExpr::Var(*index),
            (Self::Lib(ix), [bound_value, body]) => BindingExpr::Lib(*ix, bound_value, body),
            (Self::LibVar(ix), []) => BindingExpr::LibVar(*ix),
            _ => return None,
        };
        Some(binding_expr)
    }

    fn list() -> Self {
        Self::List
    }
}

impl Printable for JsOp {
    fn precedence(&self) -> Precedence {
        match self {
            Self::Apply => 50,
            Self::Binary(_) => 40,
            Self::Unary(_) => 60,
            Self::If | Self::While | Self::Return | Self::VarDecl(_) => 10,
            Self::Block | Self::List => 0,
            Self::Literal(_) | Self::Identifier(_) => 100,
            _ => 0,
        }
    }

    fn print_naked<W: Write>(expr: &Expr<Self>, printer: &mut Printer<W>) -> fmt::Result {
        let (op, args) = expr.as_ref().as_parts();
        match op {
            Self::Literal(s) | Self::Identifier(s) => {
                write!(printer.writer, "{}", s)
            }
            Self::Binary(op) => {
                if args.len() == 2 {
                    printer.print_in_context(&args[0], 40)?;
                    write!(printer.writer, " {} ", op)?;
                    printer.print_in_context(&args[1], 40)
                } else {
                     write!(printer.writer, "({} ...)", op)
                }
            }
            Self::Unary(op) => {
                write!(printer.writer, "{}", op)?;
                printer.print_in_context(&args[0], 60)
            }
            Self::Block => {
                write!(printer.writer, "{{")?;
                printer.indented(|p| {
                     p.new_line()?;
                     p.vsep(|p, i| p.print(&args[i]), args.len(), ";")
                })?;
                printer.new_line()?;
                write!(printer.writer, "}}")
            }
            Self::List => {
                printer.vsep(|p, i| p.print(&args[i]), args.len(), ";\n")
            }
            Self::If => {
                write!(printer.writer, "if (")?;
                printer.print(&args[0])?;
                write!(printer.writer, ") ")?;
                printer.print(&args[1])?;
                if args.len() > 2 {
                    write!(printer.writer, " else ")?;
                    printer.print(&args[2])?;
                }
                Ok(())
            }
            Self::While => {
                write!(printer.writer, "while (")?;
                printer.print(&args[0])?;
                write!(printer.writer, ") ")?;
                printer.print(&args[1])
            }
            Self::Return => {
                write!(printer.writer, "return")?;
                if !args.is_empty() {
                    write!(printer.writer, " ")?;
                    printer.print(&args[0])?;
                }
                Ok(())
            }
            _ => {
                write!(printer.writer, "{}", op)?;
                if !args.is_empty() {
                    write!(printer.writer, "(")?;
                    for (i, arg) in args.iter().enumerate() {
                        if i > 0 { write!(printer.writer, ", ")?; }
                        printer.print(arg)?;
                    }
                    write!(printer.writer, ")")?;
                }
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_js_op_display() {
        let op = JsOp::Binary("+".into());
        assert_eq!(format!("{}", op), "+");
        
        let apply = JsOp::Apply;
        assert_eq!(format!("{}", apply), "@");
    }

    #[test]
    fn test_teachable() {
        let var = JsOp::var::<egg::Id>(0); // DeBruijn -bash
        assert_eq!(var.operation(), &JsOp::Var(DeBruijnIndex(0)));
    }
}
