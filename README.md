# Weft

Weft is a from-scratch alternate web: one strict file format (`.weft`) for documents,
components, stores, styles, actions, types and tests; one pure, statically typed script
language (Weft Script); and Elm-style state, where every change starts as a message and
the view is a pure function of state.

The standard lives in [`docs/standard.md`](docs/standard.md). This repository is the
Rust reference engine.

## Layout

A Cargo workspace in which the client, server and test harness share one runtime crate
and differ only in the `Host` they plug into it.

| Crate | Owns |
| --- | --- |
| `weft-syntax` | Lexers and parsers for markup and every sublanguage; lossless syntax tree; formatter |
| `weft-types` | Name resolution, type checking, exhaustiveness, capability inference |
| `weft-script` | Typed IR, bytecode compiler and VM with fuel metering |
| `weft-runtime` | Message queue, instances, drafts and commits, commands, subscriptions, workers |
| `weft-style` | Style parsing, selector matching, the five-layer cascade |
| `weft-layout` | Constraint pass: stack, grid, flow and text, layer |
| `weft-render` | Display lists, surfaces, GPU and software rasterizers |
| `weft-a11y` | Accessibility tree |
| `weft-data` | Canonical binary encoding, typed JSON, snapshots |
| `weft-client` | Window, input, network, storage, capability prompts |
| `weft-server` | Bundle serving, snapshots, server functions |
| `weft-test` | Headless host, virtual clock, test runner |
| `weft-cli` | The `weft` command |
| `weft-lsp` | Language server |

## Build order

Each slice lands as its own pull request and ends with a passing test suite before the
next begins:

1. `weft-syntax` and `weft fmt`, with round-trip tests over every example in the standard.
2. `weft-types` and the `weft-script` VM, until the Counter's action tests pass headless.
3. `weft-runtime` with the test host, until the AccountSearch effects test passes.
4. `weft-style` and `weft-layout`, checked with layout-tree snapshots.
5. `weft-render` and `weft-client`, putting the Counter on screen.
6. `weft-server`, with snapshots, resumption and server functions.
7. Workers, persistence, embeds and the conformance suite.

## Use

```sh
cargo run -p weft-cli -- fmt path/to/files      # format .weft files in place
cargo run -p weft-cli -- fmt --check .          # list unformatted files, fail if any
```

Gaps found in the standard while building the engine are tracked in
[`docs/errata.md`](docs/errata.md).

## Develop

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --all
```
