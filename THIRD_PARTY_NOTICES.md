# Third-party notices

This repository vendors patched third-party crates under `patches/` (build-script
stabilization; see each directory's own license file): the base build chain
(`quote`, `serde_core`, `serde_json`, `zmij`, `wit-bindgen-rust-macro`, `tree-sitter`)
and, where present, this language's grammar crate(s):

- `tree-sitter-swift`: [alex-pinkus/tree-sitter-swift](https://github.com/alex-pinkus/tree-sitter-swift), commit
  `c4456e1a75ec9654396105144a0ba289a0ccd473`. MIT; the text is in `patches/tree-sitter-swift/LICENSE`.

All other dependencies are consumed unmodified from crates.io under their declared licenses.
