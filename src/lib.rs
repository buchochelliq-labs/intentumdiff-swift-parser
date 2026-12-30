//! Swift parser plugin, full-parse mode.
//!
//! The grammar is alex-pinkus/tree-sitter-swift, vendored under `patches/`. `project` turns its tree
//! into the names and the shape that the engine knows.

use intentumdiff_plugin_sdk::{
    cst::CstNode, hash::HashOptions, ts_convert::convert_semantic_classed_with,
};

mod project;
mod syntax;

wit_bindgen::generate!({
    path: "wit/plugin.wit",
    world: "parser-plugin",
});

use crate::exports::intentdiff::plugin::parser::ExamplePair;
use crate::exports::intentdiff::plugin::parser::Guest;
use crate::exports::intentdiff::plugin::parser::LanguageInfoRecord;
use crate::exports::intentdiff::plugin::parser::ParserMode;

const PLUGIN_METADATA: &str = include_str!("../plugin_metadata.info");

fn language_info_for(ids: Vec<String>) -> Vec<LanguageInfoRecord> {
    let metadata = intentumdiff_plugin_sdk::metadata::parse_plugin_metadata(PLUGIN_METADATA);
    ids.into_iter()
        .map(|language_id| {
            let info = metadata.language_or_default(&language_id);
            LanguageInfoRecord {
                language_id: info.language_id,
                language_name: info.language_name,
                language_short_name: info.language_short_name,
                monaco_language: info.monaco_language,
                default_filename: info.default_filename,
                language_file_extensions: info.language_file_extensions,
                author: metadata.author().to_string(),
                plugin_version: metadata.plugin_version().to_string(),
                last_updated: metadata.last_updated().to_string(),
            }
        })
        .collect()
}

struct SwiftParser;

fn error_envelope(message: &str) -> String {
    serde_json::json!({ "error": message }).to_string()
}

fn parse_source(source: &str) -> Result<CstNode, String> {
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_swift::LANGUAGE.into())
        .map_err(|_| "Failed to load swift grammar".to_string())?;
    let mut read = |source: &str| {
        parser
            .parse(source, None)
            .ok_or_else(|| "Parse failed".to_string())
    };
    let mut tree = read(source)?;
    // The grammar cannot read `func f() /* here */ {`.
    let blanked = syntax::without_inline_comments(tree.root_node(), source, &["multiline_comment"]);
    let source = blanked.as_deref().unwrap_or(source);
    if blanked.is_some() {
        tree = read(source)?;
    }
    if tree.root_node().has_error() {
        if let Some(plain) = with_single_regex_delimiters(source) {
            tree = read(&plain)?;
        }
    }
    // Labels come from the real source: what was replaced above is in no node, so it is compared.
    Ok(project::project(tree.root_node(), source))
}

/// The grammar knows the regex `#/a/#`, but not `##/a/##`, in which `/#` may stand. The outer `#`
/// and those inside are written as spaces, so no position changes. `None` when there is nothing to
/// replace.
fn with_single_regex_delimiters(source: &str) -> Option<String> {
    let mut out = source.as_bytes().to_vec();
    let mut at = 0;
    while at < out.len() {
        let run = out[at..].iter().take_while(|b| **b == b'#').count();
        let inside = at + run + 1;
        if run >= 2 && out.get(at + run) == Some(&b'/') {
            let end = [b"/".as_slice(), &b"#".repeat(run)].concat();
            let rest = &out[inside..];
            // Only a regex that starts with a line break has more than one line.
            let line = match rest.first() {
                Some(b'\r' | b'\n') => rest.len(),
                _ => rest.iter().position(|b| *b == b'\n').unwrap_or(rest.len()),
            };
            if let Some(length) = rest[..line].windows(end.len()).position(|w| w == end) {
                let close = inside + length;
                out[at..at + run - 1].fill(b' ');
                out[inside..close]
                    .iter_mut()
                    .filter(|b| **b == b'#')
                    .for_each(|b| *b = b' ');
                out[close + 2..close + 1 + run].fill(b' ');
                at = close + 1 + run;
                continue;
            }
        }
        at += run.max(1);
    }
    (out != source.as_bytes())
        .then(|| String::from_utf8(out).ok())
        .flatten()
}

fn process_impl(source: &str) -> String {
    let root = match parse_source(source) {
        Ok(root) => root,
        Err(error) => return error_envelope(&error),
    };
    let mut memo = std::collections::HashMap::new();
    let tree = convert_semantic_classed_with(
        &root,
        "0",
        None,
        &mut memo,
        &|_| false,
        &|_| true,
        &is_class_like,
        &is_method_like,
        &|node| node.text_or_empty().to_string(),
        &HashOptions::IDENTITY,
    );
    let json = tree.as_ref().map(serde_json::to_string);
    // An instance reads one or two files and is then dropped by the host. Freeing the trees piece by
    // piece before that costs fuel and gives nothing back.
    std::mem::forget((root, memo, tree));
    match json {
        Some(Ok(json)) => json,
        Some(Err(error)) => error_envelope(&format!("Serialisation error: {error}")),
        None => error_envelope("Empty semantic tree"),
    }
}

/// A member of one of these knows the name of its class.
fn is_class_like(node_type: &str) -> bool {
    matches!(
        node_type,
        "class_declaration"
            | "struct_declaration"
            | "enum_declaration"
            | "protocol_declaration"
            | "extension_declaration"
            | "actor_declaration"
    )
}

fn is_method_like(node_type: &str) -> bool {
    matches!(node_type, "function_declaration")
}

impl Guest for SwiftParser {
    fn get_parser_mode() -> ParserMode {
        ParserMode::FullParse
    }
    fn grammar_id() -> String {
        "swift".to_string()
    }
    fn detect_language(filename: String, _content: String) -> String {
        if filename.to_lowercase().ends_with(".swift") {
            "swift".to_string()
        } else {
            String::new()
        }
    }
    fn preprocess_source(source: String) -> String {
        source
    }
    fn example(_language: String) -> ExamplePair {
        ExamplePair {
            old: "import Foundation\n\nfunc greet(name: String) {\n    print(\"Hello, \" + name)\n}\n\nfunc add(a: Int, b: Int) -> Int {\n    return a + b\n}\n".to_string(),
            new: "import Foundation\n\nfunc greet(name: String) {\n    print(\"Hello, \\(name)!\")\n}\n\nfunc add(_ a: Int, _ b: Int) -> Int {\n    return a + b\n}\n\nfunc multiply(_ a: Int, _ b: Int) -> Int {\n    return a * b\n}\n".to_string(),
        }
    }
    fn process(input: String, _language: String, _filename: String) -> String {
        process_impl(&input)
    }
    fn trivia_node_types() -> Vec<String> {
        Vec::new()
    }
    fn language_ids() -> Vec<String> {
        vec!["swift".to_string()]
    }
    fn language_info() -> Vec<LanguageInfoRecord> {
        language_info_for(Self::language_ids())
    }
    fn priority() -> i32 {
        0
    }
}

export!(SwiftParser);

#[cfg(test)]
mod tests {
    use super::*;

    fn compliance_process(source: &str) -> String {
        SwiftParser::process(source.to_string(), "swift".to_string(), String::new())
    }

    fn compliance_detect(filename: &str, content: &str) -> String {
        SwiftParser::detect_language(filename.to_string(), content.to_string())
    }

    intentumdiff_plugin_sdk::plugin_compliance_tests! {
        process: compliance_process,
        detect_fn: compliance_detect,
        detect_cases: [
            ("example.swift", "", "swift"),
            ("notes.unrecognised-extension", "", ""),
        ],
        grammar_id: "swift",
        language_ids: ["swift"],
        samples: [
            &SwiftParser::example("swift".to_string()).old,
            &SwiftParser::example("swift".to_string()).new,
        ],
        exported_grammar_id: SwiftParser::grammar_id,
        exported_language_ids: SwiftParser::language_ids,
    }
    use crate::exports::intentdiff::plugin::parser::Guest;
    use intentumdiff_plugin_sdk::testing as t;

    #[test]
    fn grammar_id_nonempty() {
        assert!(!SwiftParser::grammar_id().is_empty());
    }

    #[test]
    fn parser_mode_is_full_parse() {
        assert!(matches!(
            SwiftParser::get_parser_mode(),
            ParserMode::FullParse
        ));
    }

    #[test]
    fn language_ids_contain_grammar_id() {
        assert!(SwiftParser::language_ids().contains(&SwiftParser::grammar_id()));
    }

    #[test]
    fn detect_language_known_ext() {
        assert_eq!(
            SwiftParser::detect_language("test.swift".to_string(), "".to_string()),
            "swift"
        );
    }

    #[test]
    fn detect_language_unknown_ext() {
        assert_eq!(
            SwiftParser::detect_language("test.xyz_notareal_ext_9z8y".to_string(), "".to_string()),
            ""
        );
    }

    #[test]
    fn process_impl_empty_returns_valid_json() {
        t::assert_valid_json(&process_impl(""), "process(empty)");
    }

    #[test]
    fn process_impl_whitespace_returns_valid_json() {
        t::assert_valid_json(&process_impl("   \n  "), "process(whitespace)");
    }

    #[test]
    fn playground_example_produces_functions() {
        let example = <SwiftParser as Guest>::example("swift".to_string());
        let out = process_impl(&example.new);
        t::assert_valid_json(&out, "swift example");
        t::assert_no_error(&out, "swift example");
        assert!(out.contains("function_declaration"));
        assert!(out.contains("multiply"));
    }

    fn tree(source: &str) -> serde_json::Value {
        let out = process_impl(source);
        t::assert_valid_json(&out, "swift tree");
        t::assert_no_error(&out, "swift tree");
        serde_json::from_str(&out).unwrap()
    }

    fn root_hash(source: &str) -> String {
        tree(source)["structural_hash"]
            .as_str()
            .unwrap()
            .to_string()
    }

    /// Preorder (node_type, label, [start_line, start_col, end_line, end_col]).
    fn nodes(source: &str) -> Vec<(String, String, [u64; 4])> {
        fn walk(n: &serde_json::Value, out: &mut Vec<(String, String, [u64; 4])>) {
            let p = &n["position"];
            out.push((
                n["node_type"].as_str().unwrap().to_string(),
                n["label"].as_str().unwrap().to_string(),
                [
                    p["start_line"].as_u64().unwrap(),
                    p["start_col"].as_u64().unwrap(),
                    p["end_line"].as_u64().unwrap(),
                    p["end_col"].as_u64().unwrap(),
                ],
            ));
            for c in n["children"].as_array().unwrap() {
                walk(c, out);
            }
        }
        let mut out = Vec::new();
        walk(&tree(source), &mut out);
        out
    }

    fn payload(source: &str) -> Vec<(String, String)> {
        nodes(source).into_iter().map(|(t, l, _)| (t, l)).collect()
    }

    fn find(source: &str, node_type: &str, label: &str) -> [u64; 4] {
        nodes(source)
            .into_iter()
            .find(|(t, l, _)| t == node_type && l == label)
            .unwrap_or_else(|| panic!("no {node_type} {label:?} in {:?}", payload(source)))
            .2
    }

    // Issue #4: statements sharing the closing-brace row were dropped.
    #[test]
    fn issue4_closing_line_body_statement_is_retained() {
        let old = "func f() -> Int {\n  return 1 }\n";
        let new = "func f() -> Int {\n  return 2 }\n";
        for (source, value) in [(old, "1"), (new, "2")] {
            let statement = find(source, "return_statement", "return_statement");
            assert_eq!(statement, [1, 2, 1, 10]);
            assert_eq!(find(source, "integer_literal", value), [1, 9, 1, 10]);
        }
        assert_eq!(find(old, "function_declaration", "f"), [0, 0, 1, 12]);
        assert_ne!(root_hash(old), root_hash(new));
    }

    #[test]
    fn closing_line_content_kept_on_one_and_many_lines() {
        let pairs = [
            (
                "func f() -> Int { return 1 }\n",
                "func f() -> Int { return 2 }\n",
            ),
            (
                "func f() -> Int {\n  return 1\n}\n",
                "func f() -> Int {\n  return 2\n}\n",
            ),
            ("struct S {\n  var x = 1 }\n", "struct S {\n  var x = 2 }\n"),
            (
                "class C {\n  func g() {\n    run(1) } }\n",
                "class C {\n  func g() {\n    run(2) } }\n",
            ),
            (
                "func f() -> Int {\n  let a = 1; return a }\n",
                "func f() -> Int {\n  let a = 1; return -a }\n",
            ),
        ];
        for (old, new) in pairs {
            assert_ne!(root_hash(old), root_hash(new), "{old:?} -> {new:?}");
        }
        let source = "struct S {\n  var x = 1 }\n";
        assert_eq!(find(source, "variable_declaration", "x"), [1, 2, 1, 11]);
        assert_eq!(find(source, "value_binding_pattern", "var"), [1, 2, 1, 5]);
        assert_eq!(find(source, "integer_literal", "1"), [1, 10, 1, 11]);
    }

    #[test]
    fn quoted_braces_and_comment_markers_are_payload() {
        let pairs = [
            (
                "func f() -> String {\n  return \"}\" }\n",
                "func f() -> String {\n  return \"{\" }\n",
            ),
            (
                "func f() -> String { return \"// a\" }\n",
                "func f() -> String { return \"// b\" }\n",
            ),
            (
                "func f() -> String { return \"/* a */\" }\n",
                "func f() -> String { return \"/* b */\" }\n",
            ),
            (
                "func f() -> String { return \"\\(x + 1) }\" }\n",
                "func f() -> String { return \"\\(x - 1) }\" }\n",
            ),
            ("let s = #\"a\"}\"#\n", "let s = #\"b\"}\"#\n"),
        ];
        for (old, new) in pairs {
            assert_ne!(root_hash(old), root_hash(new), "{old:?} -> {new:?}");
        }
        find(
            "func f() -> String {\n  return \"}\" }\n",
            "string_literal",
            "\"}\"",
        );
    }

    // Issue #5: an ordinary `//` comment became an expression_statement.
    #[test]
    fn issue5_ordinary_comment_is_trivia() {
        let old = "public func answer() -> Int { return 1 }\n";
        let new = "// Ordinary comment\npublic func answer() -> Int { return 1 }\n";
        assert_eq!(payload(old), payload(new));
        assert_eq!(root_hash(old), root_hash(new));
        assert!(!process_impl(new).contains("Ordinary"));
        assert_eq!(find(new, "function_declaration", "answer"), [1, 0, 1, 40]);
        assert_eq!(find(new, "modifiers", "public"), [1, 0, 1, 6]);
        assert_eq!(find(new, "type_annotation", "Int"), [1, 24, 1, 27]);
    }

    #[test]
    fn comment_and_layout_controls_are_style_only() {
        let base = "public func answer() -> Int { return 1 }\n";
        let variants = [
            "\npublic func answer() -> Int { return 1 }\n\n",
            "public func answer() -> Int { return 1 } // trailing\n",
            "/* block\n comment */ public func answer() -> Int { return 1 }\n",
            "public func answer() -> Int {\n    // inside\n    return 1\n}\n",
            "/// Doc comment\npublic func answer() -> Int { /* x /* y */ */ return 1 }\n",
        ];
        for v in variants {
            assert_eq!(payload(base), payload(v), "{v:?}");
            assert_eq!(root_hash(base), root_hash(v), "{v:?}");
        }
    }

    #[test]
    fn assessment_meaningful_edits_change_payload() {
        let pairs = [
            (
                "public func answer() -> Int { return 1 }\n",
                "public func answer() -> Int { return 2 }\n",
            ),
            (
                "public func answer() -> Int { return 1 }\n",
                "public func result() -> Int { return 1 }\n",
            ),
            (
                "public func combine(_ a: Int, _ b: Int) -> Int { return a + b }\n",
                "public func combine(_ a: Int, _ b: Int) -> Int { return a - b }\n",
            ),
            (
                "public func message() -> String { return \"caf\u{e9}\" }\n",
                "public func message() -> String { return \"cafe\u{96ea}\" }\n",
            ),
        ];
        for (old, new) in pairs {
            assert_ne!(root_hash(old), root_hash(new), "{old:?} -> {new:?}");
        }
        // UTF-8 byte columns: `"cafe雪"` is 7 chars but 9 bytes.
        let src = "public func message() -> String { return \"cafe\u{96ea}\" }\n";
        assert_eq!(
            find(src, "string_literal", "\"cafe\u{96ea}\""),
            [0, 41, 0, 50]
        );
    }

    // PR #6 review: `//` inside an extended regex literal was lexed as a line
    // comment, truncating `#/https://one.example/#` to `# / https :`.
    #[test]
    fn extended_regex_literal_is_not_a_comment() {
        let old = "let regex = #/https://one.example/#\n";
        let new = "let regex = #/https://two.example/#\n";
        assert_ne!(root_hash(old), root_hash(new));
        assert_eq!(find(old, "variable_declaration", "regex"), [0, 0, 0, 35]);
        assert_eq!(
            find(old, "regex_literal", "#/https://one.example/#"),
            [0, 12, 0, 35]
        );
        let pairs = [
            ("let r = #/https?://x/#\n", "let r = #/https?://y/#\n"),
            ("let r = #/a/*b*/c/#\n", "let r = #/a/*d*/c/#\n"),
            ("let r = ##/a/#//b/##\n", "let r = ##/a/#//c/##\n"),
            ("let r = #/a\\/#//b/#\n", "let r = #/a\\/#//c/#\n"),
            ("let r = #/\"//a/#\n", "let r = #/\"//b/#\n"),
            (
                "let r = #/\n  https:// one # comment\n/#\n",
                "let r = #/\n  https:// two # comment\n/#\n",
            ),
            ("func f() { m(#/}//a/#) }\n", "func f() { m(#/}//b/#) }\n"),
            (
                "let s = \"\\(x.matches(#/)//a/#))\"\n",
                "let s = \"\\(x.matches(#/)//b/#))\"\n",
            ),
        ];
        for (old, new) in pairs {
            assert_ne!(root_hash(old), root_hash(new), "{old:?} -> {new:?}");
        }
        // A `}` inside the regex is payload, not a block close.
        find("func f() { m(#/}//a/#) }\n", "regex_literal", "#/}//a/#");
    }

    #[test]
    fn comments_around_regex_literals_are_still_trivia() {
        let base = "let r = #/https?://x/#\nlet y = 1\n";
        let variants = [
            "let r = #/https?://x/# // trailing\nlet y = 1\n",
            "// lead\nlet r = #/https?://x/#\n/* block */ let y = 1\n",
            "let r = #/https?://x/#\n\n   let y = 1 // https://z/#\n",
        ];
        for v in variants {
            assert_eq!(payload(base), payload(v), "{v:?}");
            assert_eq!(root_hash(base), root_hash(v), "{v:?}");
        }
        // Comment markers inside multi-line and raw strings stay payload.
        assert_ne!(
            root_hash("let s = \"\"\"\n// a\n\"\"\"\n"),
            root_hash("let s = \"\"\"\n// b\n\"\"\"\n")
        );
        assert_ne!(
            root_hash("let s = #\"// a\"#\n"),
            root_hash("let s = #\"// b\"#\n")
        );
    }

    #[test]
    fn identity_and_determinism() {
        let example = <SwiftParser as Guest>::example("swift".to_string());
        assert_eq!(process_impl(&example.new), process_impl(&example.new));
        assert_eq!(root_hash(&example.old), root_hash(&example.old));
        assert_ne!(root_hash(&example.old), root_hash(&example.new));
    }

    #[test]
    fn malformed_input_never_panics() {
        let deep = "{".repeat(5000);
        let inputs = [
            "public func answer( -> Int {\n",
            "}}}\n",
            "let s = \"unterminated\n",
            "let s = \"\"\"\nopen",
            "/* open",
            "let s = \"\\(",
            "let r = #/open",
            "let r = ##/a/#\n",
            "let r = #/\nopen",
            "let r = #/a\\",
            "#",
            "#/",
            deep.as_str(),
        ];
        for src in inputs {
            t::assert_valid_json(&process_impl(src), "malformed swift");
        }
    }

    /// What is too deep is one label. It must not run two operators together.
    #[test]
    fn a_cut_tree_keeps_its_operators_apart() {
        let nested = |inner: &str| format!("let x = {}{inner}{}\n", "(".repeat(70), ")".repeat(70));
        differ(&nested("a - -b"), &nested("a -- b"));
        differ("for await a in b {}\n", "for a in b {}\n");
    }

    /// A regex ends at its first `/#`, and `##/…/##` at its first `/##`.
    #[test]
    fn two_regexes_on_a_line_are_two() {
        differ("f(#/x/#, #/y/#)\n", "f(#/x/#, #/z/#)\n");
        let labels = |src: &str| {
            let of = |(kind, label): (String, String)| (kind == "regex_literal").then_some(label);
            payload(src).into_iter().filter_map(of).collect::<Vec<_>>()
        };
        assert_eq!(labels("f(#/x/#, #/y/#)\n"), ["#/x/#", "#/y/#"]);
        assert_eq!(labels("let r = #/a/# // /#\n"), ["#/a/#"]);
        assert_eq!(labels("let r = #/a\\/#b//c/#\n"), ["#/a\\/#b//c/#"]);
        assert_eq!(labels("f(##/a/#b/##, ##/c/##)\n"), ["#/a/#b/#", "#/c/#"]);
        // A body of slashes only.
        assert_eq!(labels("f(#///#, #////#)\n"), ["#///#", "#////#"]);
        assert_eq!(labels("let r = ##///##\n"), ["#///#"]);
    }

    /// The engine reviews what is outside of the `ERROR` nodes, and never calls such a file equivalent.
    #[test]
    fn what_cannot_be_read_is_an_error_node_beside_the_rest() {
        fn collect(n: &serde_json::Value, out: &mut Vec<(String, String)>) {
            let text = |key: &str| n[key].as_str().unwrap_or_default().to_string();
            out.push((text("node_type"), text("label")));
            for child in n["children"].as_array().into_iter().flatten() {
                collect(child, out);
            }
        }
        let nodes = |src: &str| {
            let value: serde_json::Value = serde_json::from_str(&process_impl(src)).unwrap();
            assert!(value.get("error").is_none(), "{value}");
            let mut out = Vec::new();
            collect(&value, &mut out);
            out
        };
        let errors = |src: &str| nodes(src).iter().filter(|n| n.0 == "ERROR").count();
        let source = "func first(a: Int) -> Int {\n    return a\n}\nclass Box: Base {\n    func middle(a: Int) -> Int { return a > 0 ? a + 1 : f(\"x \\(a.b)\") }\n}\nfunc last() {\n    [1].map { $0 * 2 }\n}\n";
        assert_eq!(errors(source), 0);

        let broken = nodes(&source.replace("a + 1", "a + ) 1"));
        assert!(broken.iter().any(|n| n.0 == "ERROR"), "{broken:?}");
        for name in ["first", "last"] {
            assert!(broken.iter().any(|n| n.1 == name), "{name}: {broken:?}");
        }

        // Wherever the grammar fails, also in a part that the tree does not keep as it is.
        for (at, _) in source.char_indices() {
            for text in [
                source[..at].to_string(),
                format!("{} ) {}", &source[..at], &source[at..]),
                format!("{} = {}", &source[..at], &source[at..]),
            ] {
                let mut parser = tree_sitter::Parser::new();
                parser
                    .set_language(&tree_sitter_swift::LANGUAGE.into())
                    .unwrap();
                if parser.parse(&text, None).unwrap().root_node().has_error() {
                    assert!(errors(&text) > 0, "{text}");
                }
            }
        }
    }

    // ---- A real grammar ----

    fn differ(old: &str, new: &str) {
        assert_ne!(
            payload(old),
            payload(new),
            "{old:?} and {new:?} read the same"
        );
    }

    /// Each edit changes one word or operator, and the node that holds it says so.
    #[test]
    fn a_word_or_operator_that_changes_is_in_a_label() {
        for (old, new) in [
            ("let a = 1", "var a = 1"),
            ("let a: Int = b", "let a: Int8 = b"),
            ("let a: Int = b", "let a: Int? = b"),
            ("let a: [Int] = b", "let a: [Int: Int] = b"),
            ("let a: some P = b", "let a: any P = b"),
            ("private let a = 1", "public let a = 1"),
            ("private(set) var a = 1", "private var a = 1"),
            ("func f(a: Int) {}", "func f(_ a: Int) {}"),
            ("func f(a: Int) {}", "func f(a: inout Int) {}"),
            ("func f(a: Int) {}", "func f(a: Int...) {}"),
            ("func f(a: Int = 1) {}", "func f(a: Int = 2) {}"),
            ("func f() {}", "func f() throws {}"),
            ("func f() throws {}", "func f() async throws {}"),
            ("func f() -> Int {}", "func f() -> String {}"),
            ("func f() { return true }", "func f() { return false }"),
            ("func f() { break }", "func f() { continue }"),
            (
                "static func == (a: A, b: A) {}",
                "static func != (a: A, b: A) {}",
            ),
            ("class A { init() {} }", "class A { init?() {} }"),
            ("class A { init() {} }", "class A { deinit {} }"),
            ("let a = b?.c", "let a = b.c"),
            ("let a = b?.c", "let a = b!.c"),
            ("let a = b!", "let a = b"),
            ("let a = b as? C", "let a = b as! C"),
            ("let a = b is C", "let a = b as C"),
            ("let a = try b()", "let a = try? b()"),
            ("let a = try b()", "let a = b()"),
            ("let a = await b()", "let a = b()"),
            ("let a = b == c", "let a = b === c"),
            ("let a = b < c", "let a = b <= c"),
            ("let a = b..<c", "let a = b...c"),
            ("let a = b ?? c", "let a = b + c"),
            ("let a = b +++ c", "let a = b +-+ c"),
            ("let a = -b", "let a = b"),
            ("f(&a)", "f(a)"),
            ("f(a: 1)", "f(b: 1)"),
            ("f(a)", "f[a]"),
            ("let a = .b", "let a = .c"),
            ("let a = \\A.b", "let a = \\A.c"),
            ("let a = \"x \\(b)\"", "let a = \"x \\(c)\""),
            ("let a = #\"x \\#(b)\"#", "let a = #\"x \\#(c)\"#"),
            ("a += 1", "a -= 1"),
            ("if a { b() }", "guard a else { b() }"),
            ("if let a { b() }", "if var a { b() }"),
            ("if case .a = b { c() }", "if case .d = b { c() }"),
            ("if a, b { c() }", "if a || b { c() }"),
            (
                "if #available(iOS 1, *) { c() }",
                "if #available(iOS 2, *) { c() }",
            ),
            ("for a in b where c { d() }", "for a in b { d() }"),
            ("switch a { case 1: b() }", "switch a { default: b() }"),
            (
                "switch a { case .b(let c): d() }",
                "switch a { case .b(var c): d() }",
            ),
            (
                "do { try a() } catch let e as B { }",
                "do { try a() } catch let e as C { }",
            ),
            ("struct A {}", "class A {}"),
            ("struct A: B {}", "struct A: C {}"),
            ("struct A<T: B> {}", "struct A<T: C> {}"),
            ("extension A where B == C {}", "extension A where B: C {}"),
            ("enum A { case b, c }", "enum A { case b, d }"),
            ("enum A { case b(Int) }", "enum A { case b(String) }"),
            ("enum A { case b }", "enum A { indirect case b }"),
            (
                "protocol A { var b: Int { get } }",
                "protocol A { var b: Int { get set } }",
            ),
            ("var a: Int { get { 1 } }", "var a: Int { get { 2 } }"),
            (
                "var a = 1 { didSet { b() } }",
                "var a = 1 { willSet { b() } }",
            ),
            (
                "let a = { [weak b] in c() }",
                "let a = { [unowned b] in c() }",
            ),
            ("let a = { b in b }", "let a = { c in b }"),
            ("import A", "import B"),
            ("import A", "@testable import A"),
            ("import struct A.B", "import class A.B"),
            (
                "@available(iOS 1, *) func f() {}",
                "@available(iOS 2, *) func f() {}",
            ),
            ("#if A\nf()\n#endif", "#if B\nf()\n#endif"),
            // The grammar alone cannot read `##/`.
            ("let a = ##/b/##", "let a = ##/c/##"),
            (
                "let a = ##/b/##; let c = \"##/\"",
                "let a = ##/b/##; let c = \" #/\"",
            ),
        ] {
            differ(old, new);
        }
    }

    /// The names that the engine looks for in a declaration with types, a parameter and a local.
    #[test]
    fn declarations_have_types_and_names() {
        let p = payload("func f(with a: Int, b: String? = nil) -> [Int] {\n  let c: Int = a\n}\n");
        for (ty, label) in [
            ("formal_parameter", "a"),
            ("argument_label", "with"),
            ("optional_type", "String?"),
            ("nil", "nil"),
            ("type_annotation", "[Int]"),
            ("variable_declaration", "c"),
            ("variable_declarator", "c"),
            ("type_annotation", "Int"),
        ] {
            assert!(
                p.contains(&(ty.into(), label.into())),
                "{ty} {label}: {p:?}"
            );
        }
    }

    #[test]
    fn layout_changes_no_label() {
        for (old, new) in [
            (
                "let a: [Int: Int] = f(b, c)",
                "let a: [Int:Int]  =  f(b,\n    c)",
            ),
            ("let a = \"\\(f(b, c))\"", "let a = \"\\(f( b,  c ))\""),
            (
                "func f() { a.b().c() }",
                "func f() {\n    a\n        .b()\n        .c()\n}",
            ),
            // The grammar alone cannot read a comment here.
            ("func f() -> Int { 1 }", "func f() -> Int /* é */ { 1 }"),
        ] {
            assert_eq!(payload(old), payload(new), "{old:?} and {new:?}");
        }
    }

    /// The host reads 128 levels of JSON.
    #[test]
    fn a_deep_tree_is_cut_and_keeps_its_tokens() {
        let nested =
            |inner: &str| format!("let a = {}{inner}{}\n", "[".repeat(300), "]".repeat(300));
        let out = process_impl(&nested("b"));
        let (mut depth, mut deepest) = (0usize, 0usize);
        for byte in out.bytes() {
            match byte {
                b'{' => depth += 1,
                b'}' => depth -= 1,
                _ => {}
            }
            deepest = deepest.max(depth);
        }
        // An object holds a list of objects, and its position is one more.
        assert!(deepest * 2 <= 128, "{deepest}");
        differ(&nested("b"), &nested("c"));
        assert_eq!(payload(&nested("b")), payload(&nested(" /* x */ b ")));
    }
}
