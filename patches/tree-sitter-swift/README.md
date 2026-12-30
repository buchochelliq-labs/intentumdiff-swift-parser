# alex-pinkus/tree-sitter-swift, vendored

| | |
| --- | --- |
| Source | <https://github.com/alex-pinkus/tree-sitter-swift> |
| Version | `main` after 0.7.6, commit `c4456e1a75ec9654396105144a0ba289a0ccd473` of 27 December 2026 |
| Licence | MIT (`LICENSE`) |

`src/scanner.c` and the licence text are unchanged copies. `grammar.js` has one change, in
`_extended_regex_literal`: the regex `#/a/#` ends at its first `/#`, not at the last one of the line.
The project does not commit the generated `src/parser.c`. This one, and the headers beside it, were
generated from this `grammar.js` with tree-sitter 0.25.10, the version that this repository links:

```bash
npx tree-sitter-cli@0.25.10 generate --abi 14
```

`Cargo.toml`, `build.rs` and `bindings/rust/lib.rs` are ours: they only link the archive in `lib/`
for `wasm32-wasip2`, so that building the parser needs no C compiler for WebAssembly. Native builds,
such as `cargo test`, compile the C sources.

To build `lib/libtree_sitter_swift.a` again, with zig 0.17.1 (`pip install ziglang==0.17.1`), run in
this folder:

```bash
for f in parser scanner; do
  python -m ziglang cc --target=wasm32-wasi -std=c11 -O2 -g0 -fno-sanitize=undefined \
    -mbulk-memory -fvisibility=hidden -Isrc -c src/$f.c -o $f.o
done
python -m ziglang ar rcsD lib/libtree_sitter_swift.a parser.o scanner.o
```

`patches/tree-sitter/lib/libtree_sitter.a` is the runtime of the same folder's sources, built the
same way:

```bash
python -m ziglang cc --target=wasm32-wasi -std=c11 -O2 -g0 -fno-sanitize=undefined -mbulk-memory \
  -fvisibility=hidden -DNDEBUG -D_POSIX_C_SOURCE=200112L -D_DEFAULT_SOURCE \
  -Iinclude -Isrc -Isrc/wasm -c src/lib.c -o lib.o
python -m ziglang ar rcsD lib/libtree_sitter.a lib.o
```

`-fno-sanitize=undefined` matters: zig otherwise adds checks to every operation, and a dense file
then needs more fuel than the engine gives for a file that is added or deleted.
