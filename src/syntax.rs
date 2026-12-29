//! Turning a tree-sitter tree into [`CstNode`]s, the parts that hold for any language. Nothing in
//! here names a node kind of one grammar.

use intentumdiff_plugin_sdk::cst::CstNode;
use tree_sitter::Node;

/// Deepest node that keeps its children. What is below is one leaf that holds its tokens, because
/// the host reads 128 levels of JSON and a node takes two of them.
pub const MAX_NODE_DEPTH: usize = 60;

/// What a grammar calls the things that need care in every language.
pub struct Syntax<'a> {
    pub source: &'a str,
    /// Comments.
    pub trivia: &'a [&'a str],
    /// Nodes in which every character counts, such as strings.
    pub atoms: &'a [&'a str],
}

impl Syntax<'_> {
    pub fn text(&self, node: Node<'_>) -> &str {
        self.source.get(node.byte_range()).unwrap_or("")
    }

    pub fn is_trivia(&self, node: Node<'_>) -> bool {
        // Most nodes are tokens without a name, and asking for a kind is not free.
        node.is_named() && self.trivia.contains(&node.kind())
    }

    /// All children but comments, named or not.
    pub fn children<'t>(&self, node: Node<'t>) -> Vec<Node<'t>> {
        let mut cursor = node.walk();
        let mut found = Vec::with_capacity(node.child_count());
        found.extend(
            node.children(&mut cursor)
                .filter(|child| !self.is_trivia(*child)),
        );
        found
    }

    /// The first child of one kind.
    pub fn child<'t>(&self, node: Node<'t>, kind: &str) -> Option<Node<'t>> {
        let mut cursor = node.walk();
        let found = node.children(&mut cursor).find(|c| c.kind() == kind);
        found
    }

    /// The tokens under `node`, comments and layout left out. Text that the grammar gives no node
    /// is a token too. Not recursive: it is what is used where a tree is too deep to walk.
    pub fn tokens(&self, node: Node<'_>) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        let mut push = |text: &str| {
            let text = text.trim();
            if !text.is_empty() {
                found.push(text.to_string());
            }
        };
        let mut at = node.start_byte();
        let mut cursor = node.walk();
        loop {
            let here = cursor.node();
            let whole = here.child_count() == 0 || self.atoms.contains(&here.kind());
            if whole || self.is_trivia(here) {
                push(self.source.get(at..here.start_byte()).unwrap_or(""));
                if !self.is_trivia(here) {
                    push(self.text(here));
                }
                at = at.max(here.end_byte());
            } else if cursor.goto_first_child() {
                continue;
            }
            loop {
                if cursor.goto_next_sibling() {
                    break;
                }
                if !cursor.goto_parent() {
                    push(self.source.get(at..node.end_byte()).unwrap_or(""));
                    return found;
                }
            }
        }
    }

    /// The tokens of `node` as one line, spaced alike however the source is laid out.
    pub fn compact(&self, node: Node<'_>) -> String {
        let mut out = String::new();
        for token in self.tokens(node) {
            append(&mut out, &token);
        }
        out
    }

    /// The tokens of `node`, each apart from the next. For a node that is cut: this is then all that
    /// is known of it, and `a + ++b` is not `a++ + b`.
    pub fn apart(&self, node: Node<'_>) -> String {
        self.tokens(node).join(" ")
    }
}

/// Write `token` after `out`, with a space only where the reader or the language needs one.
pub fn append(out: &mut String, token: &str) {
    let is_name = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '$');
    let two_names = is_name(out.chars().next_back()) && is_name(token.chars().next());
    let spaced = |text: &str| matches!(text, "->" | "&" | "=");
    let after = out.ends_with([',', ':']) && !out.ends_with("::")
        || ["->", " &", " ="].iter().any(|end| out.ends_with(end));
    // `a - -b` is not `a--b`.
    let two_signs = ['+', '-']
        .iter()
        .any(|sign| out.ends_with(*sign) && token.starts_with(*sign));
    if !out.is_empty() && (two_names || two_signs || after || spaced(token)) {
        out.push(' ');
    }
    out.push_str(token);
}

/// A node from the start of `from` to the end of `to`. The `text` of every node is its label.
pub fn over(kind: &str, label: impl Into<String>, from: Node<'_>, to: Node<'_>) -> CstNode {
    CstNode {
        node_type: kind.to_string(),
        named: true,
        text: Some(label.into()),
        start_line: from.start_position().row as u32,
        start_col: from.start_position().column as u32,
        end_line: to.end_position().row as u32,
        end_col: to.end_position().column as u32,
        children: Vec::new(),
    }
}

pub fn leaf(kind: &str, label: impl Into<String>, node: Node<'_>) -> CstNode {
    over(kind, label, node, node)
}

/// Put an `ERROR` leaf in `out` for every place that the grammar could not read and that has none.
/// The engine never calls a file equivalent that has one, and reviews what is outside of them. A
/// projection that leaves one out would make the review claim that it has seen all of the file.
pub fn mark_errors(root: Node<'_>, out: &mut CstNode) {
    if !root.has_error() {
        return;
    }
    let place = |n: &CstNode| (n.start_line, n.start_col, n.end_line, n.end_col);
    let marked: std::collections::HashSet<_> = out
        .walk()
        .filter(|n| n.node_type == "ERROR")
        .map(place)
        .collect();
    let mut cursor = root.walk();
    loop {
        let node = cursor.node();
        // A missing token without a name is in no node: the node around it is what is known.
        let hides_an_error = || {
            let mut below = node.walk();
            node.has_error()
                && !node
                    .children(&mut below)
                    .any(|child| child.has_error() || child.is_missing())
        };
        if (node != root && (node.is_error() || node.is_missing())) || hides_an_error() {
            let error = leaf("ERROR", "ERROR", node);
            if !marked.contains(&place(&error)) {
                out.children.push(error);
            }
        }
        if node.has_error() && cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

/// Let `outer` reach as far as `inner`.
pub fn extend(outer: &mut CstNode, inner: Node<'_>) {
    let end = inner.end_position();
    outer.end_line = end.row as u32;
    outer.end_col = end.column as u32;
}

/// `source` with the comments that stand between two tokens of one line written as spaces, or `None`
/// when it has none. To the language they are spaces, but a grammar may not take a comment in every
/// place where it takes a space. No position changes.
pub fn without_inline_comments(root: Node<'_>, source: &str, comments: &[&str]) -> Option<String> {
    let mut out = source.as_bytes().to_vec();
    let mut changed = false;
    let mut cursor = root.walk();
    loop {
        let node = cursor.node();
        if comments.contains(&node.kind())
            && node.start_position().row == node.end_position().row
            && !matches!(out.get(node.end_byte()), None | Some(b'\n' | b'\r'))
        {
            out[node.byte_range()].fill(b' ');
            changed = true;
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return changed.then(|| String::from_utf8(out).ok()).flatten();
            }
        }
    }
}
