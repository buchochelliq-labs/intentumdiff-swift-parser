//! The tree of alex-pinkus/tree-sitter-swift, in the names and the shape that the engine knows.
//!
//! The grammar's tree is flat: the parameters of a function, the conditions of an `if` and the
//! braces of a block are all direct children of one node. They are grouped here.
//!
//! Every word and operator of the source must end up in a label, in a node kind, or outside every
//! node: the engine compares the text that no node covers.

use crate::syntax::{append, extend, leaf, mark_errors, over, Syntax, MAX_NODE_DEPTH};
use intentumdiff_plugin_sdk::cst::CstNode;
use tree_sitter::Node;

/// Comments.
const TRIVIA: &[&str] = &["comment", "multiline_comment"];

const ATOMS: &[&str] = &[
    "line_string_literal",
    "multi_line_string_literal",
    "raw_string_literal",
    "regex_literal",
];

/// Expressions that are named after their operator. The grammar has a kind for each level of
/// precedence. The engine knows `binary_expression`, and an `operator` leaf says which one it is.
const BINARY_KINDS: &[&str] = &[
    "additive_expression",
    "bitwise_operation",
    "check_expression",
    "comparison_expression",
    "conjunction_expression",
    "disjunction_expression",
    "equality_expression",
    "infix_expression",
    "multiplicative_expression",
    "nil_coalescing_expression",
    "open_end_range_expression",
    "open_start_range_expression",
    "range_expression",
];

const TYPE_KINDS: &[&str] = &[
    "array_type",
    "bracket_qualified_type",
    "dictionary_type",
    "existential_type",
    "function_type",
    "metatype",
    "opaque_type",
    "optional_type",
    "protocol_composition_type",
    "suppressed_constraint",
    "tuple_type",
    "type_pack_expansion",
    "type_parameter_pack",
    "user_type",
];

/// Named nodes that are a keyword or an operator.
const NAMED_OPERATORS: &[&str] = &[
    "as_operator",
    "bang",
    "custom_operator",
    "default_keyword",
    "throws",
    "try_operator",
];

/// Keywords with a node of their own that say no more than the node around them does.
const NAMED_KEYWORDS: &[&str] = &["catch_keyword", "else", "throw_keyword", "where_keyword"];

/// Kinds that stand for their children.
const TRANSPARENT: &[&str] = &[
    "directly_assignable_expression",
    "interpolated_expression",
    "lambda_function_type",
    "switch_pattern",
    "tuple_type_item",
];

/// Unnamed tokens that say no more than the kind of their node does.
const IMPLIED: &[&str] = &[
    "(",
    ")",
    "[",
    "]",
    "{",
    "}",
    "<",
    ">",
    ",",
    ";",
    ".",
    ":",
    "->",
    "=",
    "@",
    "#",
    "\\",
    "\"",
    "actor",
    "associatedtype",
    "await",
    "class",
    "deinit",
    "didSet",
    "do",
    "enum",
    "extension",
    "for",
    "func",
    "guard",
    "if",
    "import",
    "in",
    "init",
    "protocol",
    "repeat",
    "struct",
    "subscript",
    "switch",
    "typealias",
    "unsafe",
    "while",
    "willSet",
];

/// Nodes in which braces hold statements. Elsewhere the node itself holds what is in its braces.
const WITH_BLOCKS: &[&str] = &[
    "catch_block",
    "computed_getter",
    "computed_modify",
    "computed_setter",
    "didset_clause",
    "do_statement",
    "for_statement",
    "guard_statement",
    "if_statement",
    "repeat_while_statement",
    "while_statement",
    "willset_clause",
];

/// Children of a block that are not an expression with a statement around it.
const STATEMENT_KINDS: &[&str] = &[
    "ERROR",
    "associatedtype_declaration",
    "class_declaration",
    "control_transfer_statement",
    "deinit_declaration",
    "diagnostic",
    "directive",
    "discard_statement",
    "do_statement",
    "for_statement",
    "function_declaration",
    "guard_statement",
    "if_statement",
    "import_declaration",
    "init_declaration",
    "macro_declaration",
    "operator_declaration",
    "precedence_group_declaration",
    "property_declaration",
    "protocol_declaration",
    "repeat_while_statement",
    "shebang_line",
    "statement_label",
    "statements",
    "subscript_declaration",
    "switch_statement",
    "typealias_declaration",
    "while_statement",
];

/// The projected tree. What the grammar could not read is in `ERROR` nodes.
pub fn project(root: Node<'_>, source: &str) -> CstNode {
    let projection = Projection {
        syntax: Syntax {
            source,
            trivia: TRIVIA,
            atoms: ATOMS,
        },
    };
    let kind = if root.is_error() {
        "ERROR"
    } else {
        "source_file"
    };
    let mut out = over(kind, kind, root, root);
    // The root spans the whole source, also the blank lines and comments around the code.
    (out.start_line, out.start_col) = (0, 0);
    out.end_line = source.matches('\n').count() as u32;
    out.end_col = source.rsplit('\n').next().map_or(0, str::len) as u32;
    projection.statements(&projection.children(root), 1, &mut out.children);
    mark_errors(root, &mut out);
    out
}

struct Projection<'a> {
    syntax: Syntax<'a>,
}

fn is_token(node: Node<'_>, text: &str) -> bool {
    !node.is_named() && node.kind() == text
}

impl Projection<'_> {
    fn children<'t>(&self, node: Node<'t>) -> Vec<Node<'t>> {
        self.syntax.children(node)
    }

    fn compact(&self, node: Node<'_>) -> String {
        self.syntax.compact(node)
    }

    fn compact_all(&self, nodes: &[Node<'_>]) -> String {
        let mut out = String::new();
        for node in nodes {
            append(&mut out, &self.compact(*node));
        }
        out
    }

    fn child<'t>(&self, node: Node<'t>, kind: &str) -> Option<Node<'t>> {
        self.children(node).into_iter().find(|c| c.kind() == kind)
    }

    /// Whether a token is an operator or a word that the node around it does not imply.
    fn is_operator(&self, node: Node<'_>) -> bool {
        if node.is_named() {
            return NAMED_OPERATORS.contains(&node.kind());
        }
        match node.kind() {
            // `for await a in b` is another loop. An `await` expression has a node.
            "await" => node.parent().is_some_and(|p| p.kind() == "for_statement"),
            // `case` starts a pattern in a condition. In a `switch` it says nothing.
            "case" => node.parent().is_some_and(|p| p.kind() != "switch_entry"),
            kind => !IMPLIED.contains(&kind),
        }
    }

    /// Everything in `nodes`, in order, with `let a = b` of a condition as one declarator and the
    /// statements in braces as one block.
    fn each(&self, nodes: &[Node<'_>], blocks: bool, depth: usize, out: &mut Vec<CstNode>) {
        let mut at = 0;
        while let Some(&node) = nodes.get(at) {
            at += 1;
            if blocks && is_token(node, "{") {
                let rest = &nodes[at..];
                let len = rest
                    .iter()
                    .position(|n| is_token(*n, "}"))
                    .unwrap_or(rest.len());
                let end = rest.get(len).copied().unwrap_or(node);
                let mut block = over("block", "block", node, end);
                self.statements(&rest[..len], depth + 1, &mut block.children);
                out.push(block);
                at += len + 1;
            } else if node.kind() == "value_binding_pattern" {
                out.push(leaf("value_binding_pattern", self.compact(node), node));
                let rest = &nodes[at..];
                if rest
                    .first()
                    .is_some_and(|n| n.kind() == "simple_identifier")
                {
                    let ends = |n: &Node<'_>| {
                        [",", "{", "in", ")", "?"].iter().any(|t| is_token(*n, t))
                            || matches!(n.kind(), "else" | "?")
                    };
                    let len = rest.iter().position(ends).unwrap_or(rest.len());
                    self.declarator(&rest[..len], depth, out);
                    at += len;
                }
            } else if self.is_operator(node) {
                out.push(leaf("operator", self.compact(node), node));
            } else if node.is_named() && !NAMED_KEYWORDS.contains(&node.kind()) {
                self.node(node, depth, out);
            }
        }
    }

    fn all(&self, node: Node<'_>, depth: usize, out: &mut Vec<CstNode>) {
        let blocks = WITH_BLOCKS.contains(&node.kind());
        self.each(&self.children(node), blocks, depth, out);
    }

    /// `name`, `name: Type`, `name = value`: the name comes first, as the engine looks for the name
    /// that is declared in the first place.
    fn declarator(&self, parts: &[Node<'_>], depth: usize, out: &mut Vec<CstNode>) {
        let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
            return;
        };
        let mut declarator = over("variable_declarator", self.compact(*first), *first, *last);
        self.each(parts, false, depth + 1, &mut declarator.children);
        out.push(declarator);
    }

    fn statements(&self, nodes: &[Node<'_>], depth: usize, out: &mut Vec<CstNode>) {
        for &node in nodes {
            let kind = node.kind();
            if !node.is_named() {
                continue;
            }
            if kind == "statements" {
                self.statements(&self.children(node), depth, out);
            } else if STATEMENT_KINDS.contains(&kind) {
                self.node(node, depth, out);
            } else {
                let mut statement = leaf("expression_statement", "expression_statement", node);
                self.node(node, depth + 1, &mut statement.children);
                out.push(statement);
            }
        }
    }

    /// Attributes, and one node for the words between two of them.
    fn modifiers(&self, node: Node<'_>, depth: usize, out: &mut Vec<CstNode>) {
        let mut words: Option<(Node<'_>, Node<'_>, String)> = None;
        for child in self.children(node) {
            if matches!(child.kind(), "attribute" | "directive") {
                if let Some((from, to, text)) = words.take() {
                    out.push(over("modifiers", text, from, to));
                }
                self.node(child, depth, out);
            } else {
                let word = self.compact(child);
                words = Some(match words.take() {
                    None => (child, child, word),
                    Some((from, _, before)) => (from, child, format!("{before} {word}")),
                });
            }
        }
        if let Some((from, to, text)) = words {
            out.push(over("modifiers", text, from, to));
        }
    }

    /// `let a = 1, b: Int { ... }`: one declarator for each name, with its type, value and accessors.
    fn property(&self, node: Node<'_>, depth: usize, out: &mut Vec<CstNode>) {
        let mut property = leaf("variable_declaration", "variable_declaration", node);
        let mut parts: Vec<Node<'_>> = Vec::new();
        let mut named = false;
        for child in self.children(node) {
            let kind = child.kind();
            if is_token(child, ",") {
                self.declarator(
                    &std::mem::take(&mut parts),
                    depth + 1,
                    &mut property.children,
                );
            } else if kind == "pattern" {
                // A protocol writes `var` in the pattern.
                let inner = self.children(child);
                let (word, name) = match inner.first() {
                    Some(first) if first.kind() == "value_binding_pattern" => {
                        (Some(*first), &inner[1..])
                    }
                    _ => (None, &[][..]),
                };
                if let Some(word) = word {
                    property
                        .children
                        .push(leaf("value_binding_pattern", self.compact(word), word));
                    parts.extend(name);
                } else {
                    parts.push(child);
                }
                if !named {
                    named = true;
                    property.text = parts.first().map(|name| self.compact(*name));
                }
            } else if !parts.is_empty() && kind != "type_constraints" {
                parts.push(child);
            } else {
                self.declarator(
                    &std::mem::take(&mut parts),
                    depth + 1,
                    &mut property.children,
                );
                self.each(&[child], false, depth + 1, &mut property.children);
            }
        }
        self.declarator(&parts, depth + 1, &mut property.children);
        out.push(property);
    }

    /// Functions, initialisers and subscripts. The grammar gives the list of parameters no node and
    /// puts the default value of a parameter beside it.
    fn function(&self, node: Node<'_>, depth: usize, out: &mut Vec<CstNode>) {
        let mut function = leaf("function_declaration", "", node);
        let mut name = String::new();
        let mut list: Option<CstNode> = None;
        let mut closed = false;
        let mut before: Vec<Node<'_>> = Vec::new();
        for child in self.children(node) {
            let kind = child.kind();
            if closed {
                match kind {
                    // `async throws` is part of the signature.
                    "async" | "reasync" | "throws" | "throws_clause" | "rethrows" => {
                        let word = self.compact(child);
                        match function.children.last_mut() {
                            Some(last) if last.node_type == "modifiers" => {
                                extend(last, child);
                                last.text = Some(format!("{} {word}", last.text_or_empty()));
                            }
                            _ => function.children.push(leaf("modifiers", word, child)),
                        }
                    }
                    // The return type, in the node that the engine names it with.
                    _ if TYPE_KINDS.contains(&kind) => {
                        let mut returns = leaf("type_annotation", self.compact(child), child);
                        self.node(child, depth + 2, &mut returns.children);
                        function.children.push(returns);
                    }
                    _ => self.each(&[child], false, depth + 1, &mut function.children),
                }
            } else if let Some(parameters) = list.as_mut() {
                match kind {
                    ")" => {
                        extend(parameters, child);
                        closed = true;
                        function.children.extend(list.take());
                    }
                    "attribute" | "type_modifiers" => before.push(child),
                    "parameter" => {
                        let first = before.first().copied().unwrap_or(child);
                        self.parameter(first, &before, child, depth + 2, &mut parameters.children);
                        before.clear();
                    }
                    _ if child.is_named() => match parameters.children.last_mut() {
                        Some(parameter) => {
                            extend(parameter, child);
                            self.node(child, depth + 3, &mut parameter.children);
                        }
                        None => self.node(child, depth + 2, &mut parameters.children),
                    },
                    _ => {}
                }
            } else if is_token(child, "(") {
                list = Some(leaf("formal_parameters", "formal_parameters", child));
            } else {
                match kind {
                    "init" | "deinit" | "subscript" => name = kind.to_string(),
                    "?" | "!" | "bang" if name == "init" => name.push_str(&self.compact(child)),
                    "simple_identifier" => {
                        name = self.compact(child);
                        self.node(child, depth + 1, &mut function.children);
                    }
                    "func" => {}
                    // `static func == (a: A, b: A)`
                    _ if !child.is_named() || NAMED_OPERATORS.contains(&kind) => {
                        name = self.compact(child);
                        function
                            .children
                            .push(leaf("identifier", name.clone(), child));
                    }
                    _ => self.each(&[child], false, depth + 1, &mut function.children),
                }
            }
        }
        function.text = Some(name);
        out.push(function);
    }

    fn parameter(
        &self,
        first: Node<'_>,
        attributes: &[Node<'_>],
        node: Node<'_>,
        depth: usize,
        out: &mut Vec<CstNode>,
    ) {
        let parts = self.children(node);
        let names = parts
            .iter()
            .take_while(|c| c.kind() == "simple_identifier")
            .count();
        let label = parts[..names].last().map(|name| self.compact(*name));
        let mut parameter = over("formal_parameter", label.unwrap_or_default(), first, node);
        self.each(attributes, false, depth + 1, &mut parameter.children);
        // `with b: Int`: callers write `with`, and `b` is the name in the function.
        if let [outer, _] = parts[..names] {
            parameter
                .children
                .push(leaf("argument_label", self.compact(outer), outer));
        }
        self.each(
            &parts[names.saturating_sub(1)..],
            false,
            depth + 1,
            &mut parameter.children,
        );
        out.push(parameter);
    }

    /// `case a(Int), b = 2` declares two.
    fn enum_entry(&self, node: Node<'_>, depth: usize, out: &mut Vec<CstNode>) {
        let mut leading: Vec<CstNode> = Vec::new();
        let mut parts: Vec<Node<'_>> = Vec::new();
        let mut finish = |parts: &mut Vec<Node<'_>>, leading: &mut Vec<CstNode>| {
            let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
                return;
            };
            let mut constant = over("enum_constant", self.compact(*first), *first, *last);
            if let Some(before) = leading.first() {
                (constant.start_line, constant.start_col) = (before.start_line, before.start_col);
            }
            constant.children.append(leading);
            self.each(parts, false, depth + 1, &mut constant.children);
            out.push(constant);
            parts.clear();
        };
        for child in self.children(node) {
            match child.kind() {
                "case" | ";" => {}
                "," => finish(&mut parts, &mut leading),
                "indirect" => leading.push(leaf("modifiers", "indirect", child)),
                "modifiers" => self.modifiers(child, depth + 1, &mut leading),
                _ => parts.push(child),
            }
        }
        finish(&mut parts, &mut leading);
    }

    /// `a.b`, `a?.b`: the parts of it, and the name after the dot.
    fn member(&self, node: Node<'_>, depth: usize, out: &mut Vec<CstNode>) -> Option<String> {
        let parts = self.children(node);
        let (suffix, object) = parts.split_last()?;
        match object {
            // `a!.b` has the shape of `a?.b`.
            [forced] if forced.kind() == "postfix_expression" => {
                self.each(&self.children(*forced), false, depth, out)
            }
            _ => self.each(object, false, depth, out),
        }
        let name = self.children(*suffix).into_iter().find(|c| c.is_named())?;
        self.node(name, depth, out);
        Some(self.compact(name))
    }

    fn call(&self, node: Node<'_>, depth: usize, out: &mut Vec<CstNode>) {
        let parts = self.children(node);
        let subscript = parts
            .last()
            .and_then(|suffix| self.child(*suffix, "value_arguments"))
            .and_then(|arguments| self.children(arguments).first().copied())
            .is_some_and(|first| is_token(first, "["));
        let kind = if subscript {
            "subscript_expression"
        } else {
            "method_invocation"
        };
        let mut call = leaf(kind, kind, node);
        for child in parts {
            match child.kind() {
                // `a.b(c)`: the parts of `a.b` belong to the call.
                "navigation_expression" => {
                    let name = self.member(child, depth + 1, &mut call.children);
                    call.text = name.or(call.text);
                }
                "call_suffix" | "constructor_suffix" => {
                    for part in self.children(child) {
                        // `f { } completion: { }`
                        if part.kind() == "simple_identifier" {
                            let label = leaf("argument_label", self.compact(part), part);
                            call.children.push(label);
                        } else {
                            self.each(&[part], false, depth + 1, &mut call.children);
                        }
                    }
                }
                kind => {
                    if kind == "simple_identifier" || TYPE_KINDS.contains(&kind) {
                        call.text = Some(self.compact(child));
                    }
                    self.each(&[child], false, depth + 1, &mut call.children);
                }
            }
        }
        out.push(call);
    }

    fn argument(&self, node: Node<'_>, depth: usize, out: &mut Vec<CstNode>) {
        let parts = self.children(node);
        match parts
            .first()
            .filter(|first| first.kind() == "value_argument_label")
        {
            Some(name) => {
                let label = self.compact(*name);
                let mut named = leaf("named_argument", label.clone(), node);
                named.children.push(leaf("argument_label", label, *name));
                self.each(&parts[1..], false, depth + 1, &mut named.children);
                out.push(named);
            }
            None => self.each(&parts, false, depth, out),
        }
    }

    fn string(&self, node: Node<'_>, depth: usize, out: &mut Vec<CstNode>) {
        let mut string = leaf("string_literal", "", node);
        let mut label = String::new();
        let mut at = node.start_byte();
        // A raw string has a node around each `\#( ... )`, other strings do not.
        let mut parts = Vec::new();
        for part in self.children(node) {
            if part.kind() == "raw_str_interpolation" {
                parts.extend(self.children(part));
            } else {
                parts.push(part);
            }
        }
        let mut open: Option<(Node<'_>, Vec<Node<'_>>)> = None;
        for part in parts {
            if part.kind() == "raw_str_interpolation_start" || is_token(part, "\\(") {
                open = Some((part, Vec::new()));
            } else if part.kind() == "interpolated_expression" {
                if let Some((_, code)) = open.as_mut() {
                    code.push(part);
                }
            } else if is_token(part, ")") {
                let Some((from, code)) = open.take() else {
                    continue;
                };
                // The code in a string is written on one line, whatever its layout.
                let inside = code
                    .iter()
                    .map(|c| self.compact(*c))
                    .collect::<Vec<_>>()
                    .join(", ");
                label.push_str(self.syntax.source.get(at..from.end_byte()).unwrap_or(""));
                label.push_str(&inside);
                at = part.start_byte();
                let mut held = over(
                    "string_interpolation",
                    format!("{}{inside})", self.syntax.text(from)),
                    from,
                    part,
                );
                for expression in code {
                    self.argument(expression, depth + 2, &mut held.children);
                }
                string.children.push(held);
            }
        }
        label.push_str(self.syntax.source.get(at..node.end_byte()).unwrap_or(""));
        string.text = Some(label);
        out.push(string);
    }

    fn type_node(&self, node: Node<'_>, depth: usize, out: &mut Vec<CstNode>) {
        let label = self.compact(node);
        let kind = node.kind();
        if kind == "user_type" && self.child(node, "type_arguments").is_none() {
            out.push(leaf("type_identifier", label, node));
            return;
        }
        let kind = if kind == "user_type" {
            "generic_type"
        } else {
            kind
        };
        let mut typed = leaf(kind, label, node);
        for child in self.children(node).into_iter().filter(|c| c.is_named()) {
            self.each(&[child], false, depth + 1, &mut typed.children);
        }
        out.push(typed);
    }

    /// A node with its own label whose children are all kept.
    fn plain(
        &self,
        kind: &str,
        label: String,
        node: Node<'_>,
        depth: usize,
        out: &mut Vec<CstNode>,
    ) {
        let mut plain = leaf(kind, label, node);
        self.all(node, depth + 1, &mut plain.children);
        out.push(plain);
    }

    /// The name in a declaration.
    fn name(&self, node: Node<'_>) -> String {
        self.children(node)
            .into_iter()
            .find(|c| {
                matches!(c.kind(), "simple_identifier" | "type_identifier")
                    || TYPE_KINDS.contains(&c.kind())
            })
            .map_or_else(|| node.kind().to_string(), |name| self.compact(name))
    }

    fn node(&self, node: Node<'_>, depth: usize, out: &mut Vec<CstNode>) {
        let kind = node.kind();
        if TRIVIA.contains(&kind) {
            return;
        }
        if node.is_error() {
            // The engine keeps what was read whole in it, such as a function.
            let mut error = leaf("ERROR", "ERROR", node);
            if depth < MAX_NODE_DEPTH {
                self.statements(&self.children(node), depth + 1, &mut error.children);
            }
            out.push(error);
            return;
        }
        if depth >= MAX_NODE_DEPTH && node.child_count() > 0 {
            out.push(leaf(kind, self.syntax.apart(node), node));
            return;
        }
        if TRANSPARENT.contains(&kind) {
            return self.all(node, depth, out);
        }
        if BINARY_KINDS.contains(&kind) {
            return self.binary(node, depth, out);
        }
        if TYPE_KINDS.contains(&kind) {
            return self.type_node(node, depth, out);
        }
        match kind {
            "modifiers" | "parameter_modifiers" | "type_modifiers" | "type_parameter_modifiers" => {
                self.modifiers(node, depth, out)
            }
            "property_declaration" | "protocol_property_declaration" => {
                self.property(node, depth, out)
            }
            "function_declaration"
            | "protocol_function_declaration"
            | "init_declaration"
            | "deinit_declaration"
            | "subscript_declaration" => self.function(node, depth, out),
            "enum_entry" => self.enum_entry(node, depth, out),
            "call_expression" | "constructor_expression" => self.call(node, depth, out),
            "value_argument" => self.argument(node, depth, out),
            "line_string_literal" | "multi_line_string_literal" | "raw_string_literal" => {
                self.string(node, depth, out)
            }
            "navigation_expression" => {
                let mut member = leaf("member_expression", "member_expression", node);
                let name = self.member(node, depth + 1, &mut member.children);
                member.text = name.or(member.text);
                out.push(member);
            }
            "class_declaration" => {
                let parts = self.children(node);
                let word = parts
                    .iter()
                    .map(|c| c.kind())
                    .find(|k| matches!(*k, "class" | "struct" | "enum" | "extension" | "actor"));
                let kind = match word {
                    Some("struct") => "struct_declaration",
                    Some("enum") => "enum_declaration",
                    Some("extension") => "extension_declaration",
                    Some("actor") => "actor_declaration",
                    _ => "class_declaration",
                };
                self.plain(kind, self.name(node), node, depth, out);
            }
            "protocol_declaration"
            | "typealias_declaration"
            | "associatedtype_declaration"
            | "type_parameter" => self.plain(kind, self.name(node), node, depth, out),
            "function_body" => {
                let mut body = leaf(kind, kind, node);
                self.statements(&self.children(node), depth + 1, &mut body.children);
                out.push(body);
            }
            "statements" => self.statements(&self.children(node), depth, out),
            "enum_class_body" => self.plain("enum_body", "enum_body".to_string(), node, depth, out),
            "switch_entry" => self.switch_entry(node, depth, out),
            "pattern" => self.pattern(node, depth, out),
            "import_declaration" => {
                let parts = self.children(node);
                let words: Vec<Node<'_>> = parts
                    .into_iter()
                    .filter(|c| !is_token(*c, "import"))
                    .collect();
                out.push(leaf(kind, self.compact_all(&words), node));
            }
            "type_annotation" => {
                let parts: Vec<Node<'_>> = self
                    .children(node)
                    .into_iter()
                    .filter(|c| !is_token(*c, ":"))
                    .collect();
                let first = parts.first().copied().unwrap_or(node);
                let mut annotation = over(kind, self.compact_all(&parts), first, node);
                self.each(&parts, false, depth + 1, &mut annotation.children);
                out.push(annotation);
            }
            "control_transfer_statement" => {
                let parts = self.children(node);
                let word = parts.first().map_or("", |first| self.syntax.text(*first));
                let kind = match word {
                    "throw" => "throw_statement",
                    "break" => "break_statement",
                    "continue" => "continue_statement",
                    "yield" => "yield_statement",
                    _ => "return_statement",
                };
                let mut jump = leaf(kind, kind, node);
                self.each(
                    parts.get(1..).unwrap_or(&[]),
                    false,
                    depth + 1,
                    &mut jump.children,
                );
                out.push(jump);
            }
            "assignment" => {
                let left = self.children(node).first().map(|left| self.compact(*left));
                self.plain(
                    "assignment_expression",
                    left.unwrap_or_default(),
                    node,
                    depth,
                    out,
                );
            }
            "prefix_expression" => {
                let parts = self.children(node);
                match parts.as_slice() {
                    // `.red`: a member of a type that is not written.
                    [dot, name] if is_token(*dot, ".") => {
                        self.plain("member_expression", self.compact(*name), node, depth, out)
                    }
                    _ => self.unary(node, depth, out),
                }
            }
            "postfix_expression" | "try_expression" => self.unary(node, depth, out),
            "as_expression" => {
                let to = self.children(node).last().map(|to| self.compact(*to));
                self.plain("cast_expression", to.unwrap_or_default(), node, depth, out);
            }
            "attribute" => {
                let name = self.children(node).into_iter().find(|c| c.is_named());
                self.plain(
                    kind,
                    name.map_or(String::new(), |n| self.compact(n)),
                    node,
                    depth,
                    out,
                );
            }
            "inheritance_specifier"
            | "type_constraint"
            | "macro_invocation"
            | "key_path_expression"
            | "selector_expression"
            | "capture_list_item" => self.plain(kind, self.compact(node), node, depth, out),
            "lambda_function_type_parameters" => self.plain(
                "lambda_parameters",
                "lambda_parameters".to_string(),
                node,
                depth,
                out,
            ),
            "lambda_literal" => {
                let mut lambda = leaf(kind, kind, node);
                for child in self.children(node) {
                    self.each(&[child], false, depth + 1, &mut lambda.children);
                }
                out.push(lambda);
            }
            _ => {
                let (kind, label) = self.simple(node);
                if is_leaf(node.kind()) {
                    out.push(leaf(kind, label, node));
                } else {
                    self.plain(kind, label, node, depth, out);
                }
            }
        }
    }

    fn pattern(&self, node: Node<'_>, depth: usize, out: &mut Vec<CstNode>) {
        let parts = self.children(node);
        let plain = match parts.as_slice() {
            [only] => only.kind() != "pattern",
            [first, second] => {
                first.kind() == "value_binding_pattern" && second.kind() == "simple_identifier"
            }
            _ => false,
        };
        if plain {
            return self.each(&parts, false, depth, out);
        }
        let names = parts.first().is_some_and(|first| is_token(*first, "("));
        let kind = if names { "tuple_pattern" } else { "pattern" };
        self.plain(kind, self.compact(node), node, depth, out);
    }

    fn switch_entry(&self, node: Node<'_>, depth: usize, out: &mut Vec<CstNode>) {
        let mut entry = leaf("switch_entry", "switch_entry", node);
        let mut only_when = false;
        for child in self.children(node) {
            match child.kind() {
                "where_keyword" => only_when = true,
                "statements" => {
                    let mut block = leaf("block", "block", child);
                    self.statements(&self.children(child), depth + 2, &mut block.children);
                    entry.children.push(block);
                }
                _ if only_when && child.is_named() => {
                    let mut clause = leaf("where_clause", "where_clause", child);
                    self.node(child, depth + 2, &mut clause.children);
                    entry.children.push(clause);
                    only_when = false;
                }
                _ => self.each(&[child], false, depth + 1, &mut entry.children),
            }
        }
        out.push(entry);
    }

    fn unary(&self, node: Node<'_>, depth: usize, out: &mut Vec<CstNode>) {
        let operator = self
            .children(node)
            .into_iter()
            .find(|c| self.is_operator(*c))
            .map(|c| self.compact(c));
        let (kind, label) = match node.kind() {
            "try_expression" => ("try_expression", operator),
            _ => ("unary_expression", operator),
        };
        self.plain(
            kind,
            label.unwrap_or_else(|| kind.to_string()),
            node,
            depth,
            out,
        );
    }

    fn binary(&self, node: Node<'_>, depth: usize, out: &mut Vec<CstNode>) {
        let mut binary = leaf("binary_expression", "", node);
        let mut label = String::new();
        for part in self.children(node) {
            // `<` is punctuation elsewhere.
            if !part.is_named() || NAMED_OPERATORS.contains(&part.kind()) {
                let text = self.compact(part);
                label.push_str(&text);
                binary.children.push(leaf("operator", text, part));
            } else {
                self.node(part, depth + 1, &mut binary.children);
            }
        }
        binary.text = Some(label);
        out.push(binary);
    }

    /// The kind and label of every other node.
    fn simple(&self, node: Node<'_>) -> (&'static str, String) {
        let kind = node.kind();
        let text = || self.syntax.text(node).to_string();
        match kind {
            "simple_identifier" | "identifier" => ("identifier", self.compact(node)),
            "type_identifier" => match node.parent().map(|p| p.kind()) {
                Some(
                    "class_declaration"
                    | "protocol_declaration"
                    | "typealias_declaration"
                    | "associatedtype_declaration",
                ) => ("identifier", text()),
                _ => ("type_identifier", text()),
            },
            "hex_literal" => ("hex_integer_literal", text()),
            "oct_literal" => ("octal_integer_literal", text()),
            "bin_literal" => ("binary_integer_literal", text()),
            "real_literal" => ("float_literal", text()),
            "nil_literal" => ("nil", text()),
            "statement_label" => ("label", text().trim_end_matches(':').trim().to_string()),
            "lambda_parameter" => {
                let names = self.children(node);
                let name = names.iter().rfind(|c| c.kind() == "simple_identifier");
                (
                    "formal_parameter",
                    name.map_or(String::new(), |n| self.compact(*n)),
                )
            }
            "value_arguments" => ("argument_list", "argument_list".to_string()),
            "ternary_expression" => (kind, "?".to_string()),
            "catch_block" => ("catch_clause", "catch_clause".to_string()),
            "repeat_while_statement" => ("while_statement", "repeat".to_string()),
            "computed_getter" => ("getter", "get".to_string()),
            "computed_setter" => ("setter", "set".to_string()),
            "willset_clause" => ("setter", "willSet".to_string()),
            "didset_clause" => ("setter", "didSet".to_string()),
            _ if is_leaf(kind) => (kind, self.compact(node)),
            _ if node.child_count() == 0 => (kind, text()),
            _ => (kind, kind.to_string()),
        }
    }
}

fn is_leaf(kind: &str) -> bool {
    matches!(
        kind,
        "boolean_literal"
            | "diagnostic"
            | "directive"
            | "fully_open_range"
            | "getter_specifier"
            | "identifier"
            | "modify_specifier"
            | "operator_declaration"
            | "ownership_modifier"
            | "precedence_group_declaration"
            | "regex_literal"
            | "self_expression"
            | "setter_specifier"
            | "shebang_line"
            | "simple_identifier"
            | "special_literal"
            | "super_expression"
            | "type_identifier"
            | "wildcard_pattern"
    )
}
