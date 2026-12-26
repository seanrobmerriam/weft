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
