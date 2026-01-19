use crate::ast_node::{AstNode, Expr};
use crate::js_op::JsOp;
use crate::teachable::DeBruijnIndex;
use tree_sitter::{Node, Parser};

pub fn parse_js_to_expr(code: &str) -> Vec<Expr<JsOp>> {
    let mut parser = Parser::new();
    parser.set_language(tree_sitter_javascript::language()).expect("Error loading JS grammar");
    let tree = parser.parse(code, None).expect("Error parsing JS");
    let root = tree.root_node();

    let mut ctx = Context::new(code);
    let mut exprs = Vec::new();
    let mut cursor = root.walk();

    // Iterate over top-level statements
    for child in root.children(&mut cursor) {
        if child.kind() == "comment" { continue; }
        exprs.push(ctx.node_to_expr(child));
    }
    
    exprs
}

struct Context<'a> {
    source: &'a str,
    bound_vars: Vec<String>,
}

impl<'a> Context<'a> {
    fn new(source: &'a str) -> Self {
        Self { source, bound_vars: Vec::new() }
    }

    fn text(&self, node: Node<'_>) -> &'a str {
        &self.source[node.start_byte()..node.end_byte()]
    }

    fn node_to_expr(&mut self, node: Node<'_>) -> Expr<JsOp> {
        let kind = node.kind();
        match kind {
            "program" => panic!("Program node handled at top level"),
            "expression_statement" => {
                let inner = node.child(0).unwrap();
                self.node_to_expr(inner)
            }
            "parenthesized_expression" => {
                 let inner = node.child(1).unwrap(); 
                 self.node_to_expr(inner)
            }
            "block" | "statement_block" => {
                let mut stmts = Vec::new();
                let mut cursor = node.walk();
                for child in node.children(&mut cursor) {
                    let k = child.kind();
                    if k == "{" || k == "}" || k == "comment" { continue; }
                    stmts.push(self.node_to_expr(child));
                }
                Expr::from(AstNode::new(JsOp::Block, stmts))
            }
            "binary_expression" => {
                let left = node.child_by_field_name("left").unwrap();
                let right = node.child_by_field_name("right").unwrap();
                let op = node.child_by_field_name("operator").unwrap();
                let op_text = self.text(op);
                
                Expr::from(AstNode::new(JsOp::Binary(op_text.into()), [
                    self.node_to_expr(left),
                    self.node_to_expr(right)
                ]))
            }
            "unary_expression" => {
                let arg = node.child_by_field_name("argument").unwrap();
                let op = node.child_by_field_name("operator").unwrap();
                let op_text = self.text(op);
                
                Expr::from(AstNode::new(JsOp::Unary(op_text.into()), [
                    self.node_to_expr(arg)
                ]))
            }
            "if_statement" => {
                 let cond = node.child_by_field_name("condition").unwrap();
                 let consequence = node.child_by_field_name("consequence").unwrap();
                 let alternative = node.child_by_field_name("alternative");
                 
                 let cond_expr = self.node_to_expr(cond);
                 let then_expr = self.node_to_expr(consequence);
                 
                 if let Some(alt) = alternative {
                     let else_expr = self.node_to_expr(alt);
                     Expr::from(AstNode::new(JsOp::If, [cond_expr, then_expr, else_expr]))
                 } else {
                     Expr::from(AstNode::new(JsOp::If, [cond_expr, then_expr]))
                 }
            }
            "while_statement" => {
                 let cond = node.child_by_field_name("condition").unwrap();
                 let body = node.child_by_field_name("body").unwrap();
                 Expr::from(AstNode::new(JsOp::While, [
                     self.node_to_expr(cond),
                     self.node_to_expr(body)
                 ]))
            }
            "return_statement" => {
                let mut cursor = node.walk();
                let mut arg = None;
                for child in node.children(&mut cursor) {
                     if child.kind() != "return" && child.kind() != ";" && child.kind() != "comment" {
                         arg = Some(child);
                         break;
                     }
                }
                
                if let Some(a) = arg {
                    Expr::from(AstNode::new(JsOp::Return, [self.node_to_expr(a)]))
                } else {
                    Expr::from(AstNode::new(JsOp::Return, []))
                }
            }
            "arrow_function" | "function_declaration" => {
                let parameters = node.child_by_field_name("parameters").expect("Missing parameters");
                let body = node.child_by_field_name("body").expect("Missing body");
                
                // Extract param names
                let mut param_names = Vec::new();
                let mut cursor = parameters.walk();
                for child in parameters.children(&mut cursor) {
                    if child.kind() == "identifier" {
                        param_names.push(self.text(child).to_string());
                    }
                    // TODO: handle pattern matching / destructing if needed, or default values
                }
                
                // Push to scopes
                for name in &param_names {
                    self.bound_vars.push(name.clone());
                }
                
                let body_expr = self.node_to_expr(body);
                
                // Pop scopes
                for _ in &param_names {
                    self.bound_vars.pop();
                }
                
                // Wrap body in Lambdas (currying)
                // (a, b) => body   becomes   Lambda(Lambda(body))
                // Inner lambda binds 'b' ($0), Outer binds 'a' ($1).
                // This matches push order: a then b.
                // bound_vars: [..., a, b].
                // Inside body: b is index 0. a is index 1.
                
                let mut res = body_expr;
                for _ in 0..param_names.len() {
                    res = Expr::from(AstNode::new(JsOp::Lambda, [res]));
                }
                
                res
            }
            "call_expression" => {
                let function = node.child_by_field_name("function").unwrap();
                let arguments = node.child_by_field_name("arguments").unwrap();
                
                let func_expr = self.node_to_expr(function);
                
                let mut args = Vec::new();
                let mut cursor = arguments.walk();
                for child in arguments.children(&mut cursor) {
                    let k = child.kind();
                    if k == "(" || k == ")" || k == "," || k == "comment" { continue; }
                    args.push(self.node_to_expr(child));
                }
                
                // Curried application: f(a, b) -> Apply(Apply(f, a), b)
                let mut res = func_expr;
                for arg in args {
                    res = Expr::from(AstNode::new(JsOp::Apply, [res, arg]));
                }
                res
            }
            "number" | "string" | "true" | "false" | "null" | "undefined" => {
                Expr::from(AstNode::leaf(JsOp::Literal(self.text(node).into())))
            }
            "identifier" => {
                let name = self.text(node);
                if let Some(idx) = self.find_var(name) {
                    Expr::from(AstNode::leaf(JsOp::Var(DeBruijnIndex(idx))))
                } else {
                    Expr::from(AstNode::leaf(JsOp::Identifier(name.into())))
                }
            }
            _ => {
                 Expr::from(AstNode::leaf(JsOp::Identifier(format!("UNKNOWN<{}>", kind).into())))
            }
        }
    }

    fn find_var(&self, name: &str) -> Option<usize> {
        for (i, var) in self.bound_vars.iter().rev().enumerate() {
            if var == name {
                return Some(i);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_basics() {
        let exprs = parse_js_to_expr("1; x;");
        assert_eq!(exprs.len(), 2);
        
        let e0 = &exprs[0];
        assert_eq!(e0.as_ref().operation(), &JsOp::Literal("1".into()));
        
        let e1 = &exprs[1];
        assert_eq!(e1.as_ref().operation(), &JsOp::Identifier("x".into()));
    }

    #[test]
    fn test_parse_binary() {
        let exprs = parse_js_to_expr("x + 1;");
        let e = &exprs[0];
        assert_eq!(e.as_ref().operation(), &JsOp::Binary("+".into()));
        assert_eq!(e.as_ref().len(), 2);
    }
    
    #[test]
    fn test_parse_block() {
        let exprs = parse_js_to_expr("{ x; y; }");
        let e = &exprs[0];
        assert_eq!(e.as_ref().operation(), &JsOp::Block);
        assert_eq!(e.as_ref().len(), 2);
    }
    
    #[test]
    fn test_parse_if() {
        let exprs = parse_js_to_expr("if (true) { x; } else { y; }");
        let e = &exprs[0];
        assert_eq!(e.as_ref().operation(), &JsOp::If);
        assert_eq!(e.as_ref().len(), 3);
    }

    #[test]
    fn test_parse_arrow_function() {
        // (x) => x
        let exprs = parse_js_to_expr("(x) => x;");
        let e = &exprs[0];
        // Expect Lambda(Var(0))
        assert_eq!(e.as_ref().operation(), &JsOp::Lambda);
        let body = &e.as_ref().args()[0]; // Var(0)
        // body is Id, need to resolve? No, Expr wraps AstNode<Op, Expr>
        // Expr structure is `AstNode<Op, Expr>`.
        // So `e.as_ref()` returns `AstNode<JsOp, Expr<JsOp>>`.
        // `e.as_ref().args()` returns `&[Expr<JsOp>]`.
        
        let body_node = &e.as_ref().args()[0];
        assert_eq!(body_node.as_ref().operation(), &JsOp::Var(DeBruijnIndex(0)));
    }
    
    #[test]
    fn test_parse_call() {
        // f(1)
        let exprs = parse_js_to_expr("f(1);");
        let e = &exprs[0];
        // Apply(f, 1)
        assert_eq!(e.as_ref().operation(), &JsOp::Apply);
        let args = e.as_ref().args();
        assert_eq!(args[0].as_ref().operation(), &JsOp::Identifier("f".into()));
        assert_eq!(args[1].as_ref().operation(), &JsOp::Literal("1".into()));
    }
}
