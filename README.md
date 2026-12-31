# Weft

Weft is a from-scratch alternate web, designed as if HTML, CSS and JavaScript had never
happened. It has:

- **One strict file format.** A `.weft` file holds documents, components, stores, styles,
  actions, types and tests. It either parses completely or fails with one located error.
- **One script language.** Weft Script has TypeScript-shaped syntax, sound types,
  immutable values and no ambient I/O. It compiles to bytecode now and to WebAssembly
  later.
- **Elm-style state.** Every change on screen starts as a message, an action computes the
  next state from it, and the view is a pure function of that state. Effects are commands
  the runtime runs on the action's behalf.

```weft
<weft version="1">
  <component name="Counter">
    <props>
      initial: int = 0
      label: string = "Count"
    </props>
    <state>
      count: int = initial
    </state>
    <template>
      <section>
        <heading>{label}</heading>
        <output>{count}</output>
        <button on:click="decrement">Decrease</button>
        <button on:click="increment">Increase</button>
      </section>
    </template>
    <style>
      section { display: stack; gap: 1rem; }
      output { font-size: 2rem; }
    </style>
    <actions>
      increment => count += 1
      decrement => count -= 1
    </actions>
  </component>

  <tests for="Counter">
    test "increment adds one" {
      given props { initial: 3 }
      send increment
      expect state.count == 4
    }
  </tests>
</weft>
```

This repository is the Rust reference engine. The standard itself is in
[`docs/standard.md`](docs/standard.md).

## Status

The engine is built test-first, one slice of the standard's build order at a time. Each
slice is its own pull request and ends with a passing test suite before the next begins.

| Slice | What it adds | State |
| --- | --- | --- |
| 1 | `weft-syntax` and `weft fmt`, with round trips over every example in the standard | Done |
| 2 | `weft-types` and the `weft-script` VM, until the Counter's action tests pass headless | Done |
| 3 | `weft-runtime` with the test host, until the AccountSearch effects test passes | Done |
| 4 | `weft-style` and `weft-layout`, checked with layout-tree snapshots | Done |
| 5 | `weft-render` and `weft-client`, putting the Counter on screen | Done |
| 6 | `weft-server`, with snapshots, resumption and server functions | |
| 7 | Workers, persistence, embeds and the conformance suite | |

Today you can parse, format and type-check `.weft` files and run their action and effect
tests on the runtime, with commands resolved by the test host instead of mocks. Style
blocks are type-checked, and `weft layout` renders a component's template against its
state, runs the five-layer cascade and prints the layout tree. `weft render` paints it to
a PNG with the deterministic software rasterizer, and render tests (`render`, role
queries like `button("Save")`, and `click`) run headless. `weft run` opens a component
in a window, where clicks run its actions.
The checker reports features that need a later slice (derived values,
stores, subscriptions, lifecycle handlers, lambdas, most methods and commands beyond
`time.after` and `http.get`, generics beyond `Result` and `Cmd`, and `decimal`) as "not
supported yet" rather than misreading them.

Where the standard needed a decision while building the engine, it is recorded in
[`docs/errata.md`](docs/errata.md).

## Getting started

You need a recent stable Rust toolchain (edition 2024, Rust 1.85 or later).

```sh
cargo build --workspace
cargo install --path crates/weft-cli   # puts `weft` on your PATH
```

Or run the command without installing it: `cargo run -p weft-cli -- <command>`.

## The `weft` command

| Command | Does |
| --- | --- |
| `weft fmt [paths]` | Formats `.weft` files in place in the one canonical style. Directories are searched recursively; `-` formats standard input to standard output. |
| `weft fmt --check [paths]` | Lists files that aren't formatted and exits with 1, without writing. |
| `weft check [paths]` | Type-checks files, style blocks included, and prints the first error in each as `file:line:column: message`. |
| `weft test [paths]` | Runs the `tests` blocks in each file. |
| `weft layout <file> [--component Name] [--width px]` | Prints the layout tree of the file's document, or of a component mounted with its default props (default width 800). |
| `weft render <file> --out file.png [--component Name] [--width px]` | Paints the same tree to a PNG with the software rasterizer. |
| `weft run <file> [--component Name]` | Opens the document or component in a window. Clicks run `on:click` handlers, and timers fire on the real clock. |

Paths default to the current directory. For example, running the Counter's tests from
the standard:

```console
$ weft test crates/weft-test/tests/modules
crates/weft-test/tests/modules/counter.weft
  ok    Counter > increment adds one
  ok    Counter > renders the label and the count
  ok    Counter > increment then decrement returns to the start

3 passed, 0 failed, 0 skipped
```

A typo in a message is a compile error, located inside the attribute:

```console
$ weft check counter.weft
counter.weft:19:27: `incremnt` is not a message of `Counter`; its messages are `increment`, `decrement`
```

`weft test` runs `given props`, `given state`, `send`, `expect` and `forall` properties,
plus the effect steps: `commands` and `pending` show commands as data, `resolve name with
value` finishes one, and `advance 250ms` fires timers on a virtual clock. A property tries
100 reproducible values and shrinks a failure to the smallest counterexample. Render
tests mount a component with `render Counter(label: "Votes")`, find elements with role
queries like `heading()` or `button("Increase")`, read their `.text` and `click` them.
`press` is skipped until keyboard focus lands. The AccountSearch effects test
from the standard runs as written:

```console
$ weft test crates/weft-test/tests/modules/account-search.weft
crates/weft-test/tests/modules/account-search.weft
  ok    AccountSearch > only the settled query reaches the network

1 passed, 0 failed, 0 skipped
```

`weft layout` mounts a component with its default props, renders its template, styles it
and lays it out. Text is measured with fixed metrics (each character is half the font
size wide), so the numbers are the same on every machine:

```console
$ weft layout --width 320 crates/weft-test/tests/modules/counter.weft
Counter 0,0 320x202.4
  section 0,0 320x202.4
    heading 0,0 320x44.8
      line 0,0 80x44.8 "Count"
    output 0,60.8 320x44.8
      line 0,60.8 16x44.8 "0"
    button 0,121.6 90x32.4
      line 13,126.6 64x22.4 "Decrease"
    button 0,170 90x32.4
      line 13,175 64x22.4 "Increase"
```

`weft render` paints the same tree with the software rasterizer. Its output is
byte-for-byte the same on every machine, so the pixel snapshots in
`crates/weft-test/tests/pixels` are exact:

```console
$ weft render --width 320 --out counter.png crates/weft-test/tests/modules/counter.weft
wrote counter.png (320x203)
```

![The Counter painted by weft render](docs/images/counter.png)

`weft run` opens the same Counter in a window, and clicking Increase counts up:

```console
$ weft run crates/weft-test/tests/modules/counter.weft
```

On Linux, the window needs `libxkbcommon-x11` (or a Wayland session) at run time; most
desktops have it already.

## Workspace layout

The client, server and test harness will share one runtime crate and differ only in the
`Host` they plug into it.

| Crate | Owns | State |
| --- | --- | --- |
| `weft-syntax` | Lexers and parsers for markup and every sublanguage; lossless syntax tree; formatter | Built |
| `weft-types` | Name resolution, type checking, exhaustiveness; typed HIR | Built (slice 2 subset) |
| `weft-script` | Bytecode compiler and VM with fuel metering | Built (slice 2 subset) |
| `weft-test` | Test host with a virtual clock, the test runner, and layout and pixel snapshots | Action, effect and render tests; layout and pixel snapshots |
| `weft-cli` | The `weft` command | `fmt`, `check`, `test`, `layout`, `render`, `run` |
| `weft-runtime` | Message queue, instances, commits, command names and policies, the `Host` seam | Built (slice 3 subset) |
| `weft-style` | Style parsing, selector matching, the five-layer cascade | Built (slice 4 subset) |
| `weft-layout` | Constraint pass: stack, grid, flow and text, layer | Built (slice 4 subset) |
| `weft-render` | Display lists, surfaces, GPU and software rasterizers | Display list and software rasterizer |
| `weft-a11y` | Accessibility tree | Placeholder |
| `weft-data` | Canonical binary encoding, typed JSON, snapshots | Placeholder |
| `weft-client` | Window, input, network, storage, capability prompts | Session, window and clicks; timers only |
| `weft-server` | Bundle serving, snapshots, server functions | Placeholder |
| `weft-lsp` | Language server | Placeholder |

Other places worth knowing:

- `docs/standard.md`: the Weft standard, version 1 draft.
- `docs/errata.md`: gaps in the standard and how the engine resolves them.
- `crates/weft-syntax/tests/examples/`: every example from the standard, as fixtures.
- `crates/weft-syntax/tests/formatted/`: the canonical formatting of each example.
- `crates/weft-test/tests/modules/`: the Counter and AccountSearch examples with their
  tests, as written in the standard.
- `crates/weft-test/tests/layout/`: layout-tree snapshots (`UPDATE_GOLDEN=1` rewrites them).

## Developing

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --all
```

CI runs the same three checks, with warnings treated as errors, on every push to `main`
and every pull request.

Work test-first: write the failing test, then the code. A few conventions:

- The round-trip tests in `crates/weft-syntax/tests/examples.rs` check that every example
  parses, stays lossless, formats idempotently, keeps its meaning and matches its golden
  file. After a deliberate change to the formatting style, regenerate the golden files
  with `UPDATE_GOLDEN=1 cargo test -p weft-syntax --test examples` and review the diff.
- When the standard is silent or ambiguous, pick a reasonable answer, write a test for it
  and add an entry to `docs/errata.md`.
- A feature that belongs to a later slice should fail with a clear "not supported yet"
  error, never be accepted and ignored.
