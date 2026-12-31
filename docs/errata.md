# Errata and decisions

Gaps in `standard.md` found while building the reference engine, and how the engine
resolves them. Each entry names the slice that hit it. These are proposals until the
standard is updated.

## Slice 1: syntax and formatting

1. **Markup comments.** The Events example uses `<!-- in a parent -->`, but the markup
   grammar has no comments. The engine accepts `<!-- ... -->` anywhere markup content
   can appear and treats it as trivia.
2. **`<case>` takes a pattern.** `<case Failed(reason)>` doesn't fit the attribute
   grammar. After `case` and a space, the engine parses a Weft Script pattern up to the
   tag's `>` or `/>`.
3. **`let:` in slots.** `<fill name="row" let:item>` uses a prefix the grammar doesn't
   list, with no value. The engine accepts it as a bare attribute; the grammar's
   `prefix` should add `let:`.
4. **Elements inside expressions.** `<defer fallback={<Spinner />}>` puts markup inside
   an expression. The engine reads an element wherever an expression can start (after
   `{ ( [ , = => :`).
5. **Command bindings are expressions.** `-> msg` and `as name [policy]` appear after
   `do`, in subscriptions and inside test list literals
   (`expect pending == [time.after(250ms) -> settled("acm") as wait]`). The engine
   parses them as one lowest-precedence expression form usable anywhere.
6. **Directive names.** Modifiers can carry arguments (`.debounce(300ms)`) and chords
   (`.mod+s`), so attribute names allow `+` and a parenthesized suffix.
7. **Whitespace in markup text.** The standard doesn't say what whitespace means. The
   engine treats runs of whitespace in text as one space, and whitespace at the start
   and end of an element's content as insignificant. `weft fmt` relies on this.
8. **Unknown elements and attributes.** The standard makes them parse errors. Checking
   them needs the element registry and attribute types, so they are reported by
   `weft-types` (slice 2). The parser itself rejects unclosed and mismatched tags and
   duplicate attributes.
9. **Statement separators.** Statements end at `;` or a newline. A `(` or `[` at the
   start of a line begins a new statement rather than a call or index.
10. **Lambda bodies.** In `d => { ...d, tags: [] }` the braces are a record, so a lambda
    body starting with `{` is always a record literal. Block-bodied lambdas are not
    expressible; use a named `fn`.
11. **`return` and `<-`.** The server example uses `return` and `let x <- task`, which the
    action grammar lacks. The parser accepts them in any statement block; the checker
    will limit them to server functions.
12. **Alignment.** The standard's examples align columns (`up   =>`, theme values,
    routes). The canonical style uses single spaces, so `weft fmt` removes alignment.

## Slice 2: types, the script VM and action tests

13. **Ranges in `forall`.** `forall start: int in -1000..1000` doesn't say whether the end
    is included. The engine treats `a..b` as half-open, like most languages: `a` up to
    but not including `b`.
14. **Events in tests.** The standard names `commands` and `pending` for tests but gives
    no name for emitted events. The engine uses `events`: the events the last `send`
    emitted, compared with `==` like any list (`expect events == [changed(2)]`).
15. **When a component mounts in a test.** `given props` must come before the component
    mounts, and it mounts at the first step that needs state (`given state`, `send` or
    `expect`). State initializers run once at that point.
16. **Property runs.** A property tries 100 values: the range's bounds and the values
    next to zero first, then a fixed pseudo-random spread, so every run is the same. A
    failure shrinks toward zero (or the nearest bound) and reports the smallest
    counterexample.
17. **String concatenation.** The standard makes `"1" + 1` a type error but doesn't say
    whether `+` joins two strings. The engine allows `string + string`.
18. **Optionals.** A `T` is accepted wherever a `T?` is expected, and `some(p)` matches the
    present case. Nested optionals (`T??`) are rejected.
19. **Event payloads in templates.** `event` in an `on:` message is untyped until the
    element registry defines each element's events (build order step 5), so arguments
    built from it aren't checked yet.

## Slice 3: the runtime and effect tests

20. **`Hit` and `hit()`.** The AccountSearch example and its test use the type `Hit` and the
    function `hit` without defining them. The engine's copy of the example defines
    `type Hit = { name: string }` and `fn hit(name: string): Hit`.
21. **`HttpError`.** The standard uses `e.message` but doesn't define the type. The engine
    defines `HttpError` as the record `{ message: string, status: int }`.
22. **Where a command's result goes.** `do time.after(250ms) -> settled(q)` names a
    complete message, but `do http.get<T>(url) -> found` names one that needs the
    result. The rule the engine uses: a command that yields nothing (`time.after`) targets
    a complete message; any other command's result is passed as the target's last
    argument, after any arguments the binding gives.
23. **`commands` and `pending`.** `commands` lists every command the last action started,
    in order, including one a `first` policy then ignored. `pending` lists the commands
    still running, in the order they started; one waiting behind a `queue` policy isn't
    running yet, so it isn't listed.
24. **When two commands are equal.** Commands compare equal when the effect, its
    arguments, the target message and its arguments, the name and the policy all match.
    Type arguments compare by their resolved type, so `Hit[]` matches its alias.
25. **What `${...}` can show.** The standard has no implicit conversions, but string
    interpolation has to show values. The engine allows strings, numbers, booleans and
    durations inside `${...}` and rejects records, lists and unions.
26. **Duration literals.** The units are `ms`, `s`, `m` and `h`, with whole numbers:
    `250ms`, `1s`, `5m`.
27. **A trapped action in a test.** The standard delivers `@error` to the component.
    Lifecycle handlers aren't supported yet, so a trap fails the test, naming the action
    and the trap, and the state is rolled back.

## Slice 4: styling and layout

28. **What `flow` and `stack` mean by default.** "`flow` is the default for text elements"
    doesn't list them. The engine treats `heading`, `p`, `quote`, `code`, `codeblock`,
    `math`, the inline elements, `item`, `term`, `def`, `caption`, `cell`, `output`, `label`
    and `button` as text elements; everything else, including unknown elements and a
    component's host box, is a `stack`.
29. **Which elements sit inside a line.** Inside a `flow` box, `em`, `strong`, `mark`,
    `sub`, `sup`, `kbd`, `abbr`, `time`, `link`, `code` and `break` join the lines of text;
    any other child starts a block. This slice doesn't give inline elements boxes of their
    own: their text joins the line, and their font size can make the line taller.
30. **Engine defaults.** The standard names the layer but not its contents. The engine's
    defaults are a style sheet (`ENGINE_DEFAULTS` in `weft-style`): headings are bold and
    sized by level (2rem, 1.5rem, 1.25rem, 1.125rem), where the level counts enclosing
    `section`, `article`, `aside` and `nav`; buttons get padding, a 1px border and
    `inline-size: fit`.
31. **`rem`, `ch` and the reader's minimum font size.** `rem` is always 16px, so a reader
    who raises the minimum font size makes text bigger without moving layouts that are
    sized in `rem`. `ch` is half an `em`, matching the test metrics.
32. **Whose constraint a container query reads.** "The constraint the parent passed down"
    is read as the inline size offered to the element the rule matches. A block-size
    query doesn't hold yet, because no constraint is passed down in the block direction.
    Intrinsic sizes are measured under the same constraint the parent was given.
33. **Scope and combinators.** Every compound in a component's selector must match an
    element its own template created, except `:host`, which matches its own box. So
    `:host > section` works, but `main section` can't depend on where the component is
    placed. The engine's defaults reach every scope.
34. **Which rules are the instance layer.** A parent's rules for a child's host box (by
    the component's name) and for its parts (`::part`) are layer 4. The child's own
    `:host` rules are layer 3, so the parent wins.
35. **Colors.** There are no named colors besides `currentcolor` and `transparent`, which
    keeps every color an explicit value: OKLCH, `rgb()`, hex, `color-mix()` or
    `light-dark()`. `color-mix()` stays unresolved in the computed style for the renderer.
36. **`padding` with several values.** Two values are block then inline; four are
    block-start, inline-end, block-end and inline-start, in that order. `gap` with two
    values is block then inline.
37. **Text measuring and line breaking.** Until the renderer brings real fonts, text is
    measured with fixed metrics (each character advances half the font size) and lines
    break at spaces. UAX 14 line breaking, bidirectional text, hyphenation, `balance`,
    `pretty` and `justify` (which lays out like `start`) arrive with real text shaping.
38. **What layout leaves for later.** Anchored popovers in the top layer, `sticky`,
    scrolling, `subgrid`, `minmax()`, the block direction of writing modes, and fraction
    tracks' minimum content sizes are parsed and type-checked but not laid out yet.
    `weft check` doesn't yet flag a rule that a later rule always overrides.
39. **Template whitespace.** Text in a template keeps its words; each run of whitespace
    becomes one space, and whitespace at the start and end of an element is dropped. In a
    stack, grid or layer, text that is only whitespace makes no box, and other loose text
    gets an anonymous `flow` box.
40. **No `taffy` or `parley` yet.** The implementation map suggests them for
    `weft-layout`. This slice lays out with its own small engine instead, so every
    decision above is explicit and the layout snapshots stay exact. Real text shaping can
    still come from `parley` behind the `Measure` trait.
41. **Render tests run headless.** A test's `render Comp(prop: value)` step mounts the
    component with those props and must come first; props are named, and unknown or
    mistyped ones are check errors. Role queries such as `heading()` and
    `button("Increase")` match an element whose tag is the role. The label is the
    element's `label` attribute if it has one, otherwise its trimmed text. A query with
    no label must match exactly one element; the error names how many matched and
    suggests a label. `query.text` is the element's text, and `click query` runs the
    element's `on:click` with the event as `()`. `press` waits for keyboard focus.
42. **The software rasterizer is the reference.** Pixel snapshots come from
    `weft-render`'s software rasterizer, which covers edge pixels by area, blends in
    straight-alpha sRGB, and converts OKLCH and `color-mix` through OKLab, clipping
    out-of-gamut channels. It uses no floating-point library calls whose results vary by
    platform beyond the standard `powf` and `cbrt`, so the same tree gives the same PNG
    bytes everywhere CI runs. The GPU path will be checked against it, not the other way
    round.
43. **Paint order.** Each box paints its background, then its border inside its edge,
    then its children in tree order, with text at its lines. `opacity` multiplies down
    the tree into each item's alpha rather than compositing a group; group compositing
    comes with layers.
44. **A built-in fallback font.** Until real fonts arrive, text is drawn with a 5 by 7
    pixel font for printable ASCII, scaled so each character fills the fixed metrics'
    half-em cell, and centred in its line box. Other characters draw as an empty box.
    Snapshots therefore check layout and color faithfully but not glyph shapes.
45. **No new dependencies for painting.** The implementation map suggests `vello`,
    `wgpu` and `tiny-skia`. The reference rasterizer and its PNG writer (stored deflate
    blocks) are in-house, so snapshots don't move when a dependency changes. The window
    client, which needs a windowing crate, waits for a decision on dependencies.
46. **One session for tests and the window.** `weft-client` loads a module into an
    `App` and runs it in a `Session` on any host. The test runner's snapshots, `weft
    render` and the window all build frames the same way, so a snapshot shows what the
    window shows. The window is behind the crate's `window` feature, which `weft-test`
    turns off.
47. **Clicks.** A left click goes to the innermost laid-out element under the pointer;
    later siblings win, as they paint on top. If that element has no `on:click`, its
    ancestors are tried in turn. A click on a line of text reaches the element the line
    belongs to. Handler arguments run with the event as `()`, as in tests.
48. **The window's pixels.** The window lays the view out at its width in layout
    pixels, paints it at the display's scale with the software rasterizer, and clips
    what doesn't fit. There's no scrolling, hover, focus or keyboard input yet.
49. **What the client host runs.** The desktop host runs `time.after` on the real clock.
    Other commands, `http.get` included, never finish; the window says so on standard
    error, once per command, until their capabilities and prompts arrive.
50. **`winit` and `softbuffer`.** The window uses `winit` 0.30 and `softbuffer` 0.4 (a
    decision of Dec 31). On Linux, `winit` loads `libxkbcommon-x11` (or the Wayland
    equivalent) when the window opens, so that library has to be installed to run
    `weft run`; building and the tests don't need it.
