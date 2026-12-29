fn main() {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let target = std::env::var("TARGET").unwrap_or_default();
    if target == "wasm32-wasip2" {
        println!("cargo:rustc-link-lib=static=tree_sitter_swift");
        println!("cargo:rustc-link-search=native={manifest}/lib");
        println!("cargo:rerun-if-changed=lib/libtree_sitter_swift.a");
        return;
    }

    let mut cfg = cc::Build::new();
    cfg.std("c11").include("src").warnings(false);
    if std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default() == "msvc" {
        cfg.flag("-utf-8");
    }
    cfg.file("src/parser.c")
        .file("src/scanner.c")
        .compile("tree_sitter_swift");
    println!("cargo:rerun-if-changed=src");
}
