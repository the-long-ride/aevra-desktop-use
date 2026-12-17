# Bundled Code Mode and helper notices

These notices are included with both Aevra Desktop and its headless CLI.
The app's own license is shipped separately as `LICENSE`.

- `AEVRA-CORE.txt`: the MIT notice shared by the pinned [canonical helper](https://github.com/the-long-ride/aevra/tree/da24d727cb4bc1154d13bbd0a6292e66da7a85ef) and [Code Mode runner/guest](https://github.com/the-long-ride/aevra/tree/71500fe542c8110facdd1c466025bb4b03ec99b8/tooling/code-mode).
- `WASMTIME.txt`: the Apache 2.0 license with the LLVM exception from the locked Wasmtime 49.0.7 crate.
- `BOA-MIT.txt` and `BOA-UNLICENSE.txt`: the MIT and Unlicense alternatives published by [Boa 0.22.0](https://github.com/boa-dev/boa/tree/337a3668a0dc86dd401ea20906e782249a64a228).

Desktop's `Cargo.lock` and the pinned runner/guest lockfiles identify the rest of the dependency graph.
