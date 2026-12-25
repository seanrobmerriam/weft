# Alternate web standard

Version 1 draft, Dec 25, 2026

## Summary

Weft is a from-scratch replacement for HTML, CSS and JavaScript built on one rule: every change on screen starts as a message, an action computes the next state from it, and the view is a pure function of that state.

- **One file format.** A `.weft` file holds documents, components, stores, styles, actions, types and tests.
- **One script language.** Weft Script is a small, statically typed, expression-first language with TypeScript-shaped syntax, sound types, immutable values and no ambient I/O. It compiles to WebAssembly. Heavier code can be any language that builds a Wasm component.
- **Effects are data.** Actions never touch the network, clock or storage. They return commands; the runtime runs them and sends the results back as messages. Every component is testable without mocks, and every session can be replayed from its message log.
- **Scoped styling.** A component’s styles only reach its own template. The cascade is five ordered layers with no specificity.
- **Modern layout only.** Stack, grid, layer and flow, with container queries and logical directions. No floats, no margin collapse.
- **Documents first.** A page with no actions renders with no script engine at all, so the reading web stays cheap, fast and indexable.

The last section answers the questions the Counter example raises and records the three design calls decided on Dec 25, 2026: state per component with shared stores, Weft Script as the language, and no margins or specificity in version 1.

## Principles and the layer map

Each principle answers a mistake the real web had to live with for decades.

1. **State changes only through messages.** No code anywhere mutates the view or shared state directly. This is the Elm architecture, applied to every component.
2. **Pure core, effects at the edge.** Actions and templates are pure. Only the runtime performs I/O, and only on behalf of a command an action returned.
3. **Strict syntax, one parse.** Every `.weft` file either parses or fails with a precise error. No tag soup, no error recovery that guesses, no quirks mode.
4. **Types everywhere.** Props, state, messages, events, HTTP bodies and storage all share one type system, checked before anything runs.
5. **Local by default.** Styles, events and state belong to the component that declares them. Crossing a boundary takes an explicit prop, event, part or store.
6. **No ambient authority.** A document declares the capabilities it needs (hosts, storage, camera). Anything undeclared fails closed.
7. **Determinism.** Same state plus same message gives the same next state and the same commands, on every engine. That makes tests, replay and server rendering reliable.
8. **Accessible by construction.** Elements and controls carry their semantics. A control without a label is a compile error, not a lint warning.
9. **Versioned, not frozen.** Each file declares the standard version it targets, so the language can drop mistakes instead of keeping them forever.

| Area | Weft’s answer |
| --- | --- |
| Documents | `.weft` modules: strict markup with typed attributes and `{expr}` interpolation |
| Layout | `stack`, `grid`, `layer`, `flow`; container queries; logical directions; no margins |
| Controls | A standard library of typed, styleable components with fixed events, parts and keyboard behavior |
| Styling | CSS-shaped syntax, nesting built in, design tokens, OKLCH color |
| Cascade | Five ordered layers, last rule wins inside a layer, no specificity, no `!important` |
| Reactivity | Compiled bindings with static dependency masks; no virtual DOM |
| Interaction | Typed events mapped to messages; unified pointer, keyboard and gesture input |
| Execution | Weft Script, compiled to Wasm; Wasm components for heavy code |
| Concurrency | One run-to-completion message loop per document; commands run in parallel; workers are supervised actors |
| Rendering | Retained tree, incremental style and layout, display list, GPU compositing; server snapshots that resume without replay |
| Data | Typed HTTP commands, typed server functions, versioned persistent stores, canonical binary encoding |
| Tooling | One `weft` CLI: format, check, test, serve, build, language server, time-travel debugger |

## Documents

A `.weft` file is a UTF-8 module that either parses completely or is rejected with a located error. Its media type is `application/weft`.

### File structure

Every file has one root, `<weft version="1">`, whose children are top-level items:

| Item | Purpose |
| --- | --- |
| `<import>` | Brings components, stores, types or functions in from another module |
| `<type>` | Declares shared types (records, unions, aliases) in Weft Script syntax |
| `<theme>` | Declares design tokens (see Styling and cascade) |
| `<component>` | A reusable piece of UI with props, state, template, style and actions |
| `<store>` | Shared state with actions and no template |
| `<worker>` | A supervised actor that runs off the UI thread |
| `<server>` | Functions that run only on the server and are called as commands |
| `<document>` | The page itself: metadata, optional routes, and a body |
| `<tests>` | Tests for anything in the module |

### Two parse modes

Markup is parsed by the markup grammar below. The bodies of `props`, `state`, `derived`, `events`, `uses`, `actions`, `subscriptions`, `shortcuts`, `routes`, `persist`, `migrate`, `script`, `server`, `type`, `meta`, `theme`, `style` and `tests` are raw blocks, each handed to its own sublanguage. A raw block ends at the first matching close tag outside a string literal, so sublanguage lexers must be string-aware. This is the one rule that lets one file carry several languages without escaping.

### Markup grammar

```
module     = "<weft" ws "version=" string ws? ">" item* "</weft>" ;
element    = "<" name attr* ws? ( "/>" | ">" node* "</" name ">" ) ;
node       = element | control | interp | text ;
attr       = ws ( plain | directive ) ;
plain      = name [ "=" ( string | interp ) ] ;          (* bare name = true *)
directive  = prefix name { "." modifier } "=" ( string | interp ) ;
prefix     = "on:" | "bind:" | "class:" | "style:" ;
interp     = "{" expr "}" ;                              (* Weft Script expression *)
control    = if | each | match | await | slot ;
name       = lower { lower | digit | "-" }               (* built-in element *)
           | upper { alnum } { "." upper { alnum } } ;  (* component, e.g. Ui.Card *)
text       = { char - ( "<" | "{" | "}" | "\\" ) | escape } ;
escape     = "\\" ( "<" | "{" | "}" | "\\" ) ;
```

There are no named entities; UTF-8 makes them unnecessary. Lowercase names are built-in elements and capitalized names are components, so the parser never guesses. Unknown elements, unknown attributes, duplicate attributes and unclosed tags are all errors.

### Typed attributes

Every attribute has a declared type. A quoted value is a literal of that type (`width="12rem"` is a length, `max="10"` is an int, `to="./notes.weft"` is a URL), checked at compile time. A braced value is an expression of that type. This removes the real web’s habit of storing everything as a string and parsing it later.

### Document elements

- **Structure:** `section`, `article`, `aside`, `nav`, `header`, `footer`, `main`.
- **Text:** `heading`, `p`, `quote`, `code`, `codeblock lang="…"`, `math`, `break`.
- **Inline:** `em`, `strong`, `mark`, `sub`, `sup`, `kbd`, `abbr title="…"`, `time value={instant}`, `link to="…"`.
- **Lists:** `list kind="bullet|ordered|plain"` with `item`; `terms` with `term` and `def`.
- **Media:** `image src alt` (or `decorative`), `video`, `audio`, `figure` with `caption`.
- **Data:** `table` with typed `column` declarations, `row`, `cell`; `output` (a polite live region).

A `heading` has no level attribute. Its level is the depth of its enclosing sections, so outlines can’t skip levels and components can be nested anywhere without renumbering.

### A plain document

```
<weft version="1">
  <document>
    <meta>
      title: "Settlement windows"
      lang: "en"
      description: "How intraday settlement batches close."
    </meta>
    <body>
      <article>
        <heading>Settlement windows</heading>
        <p>Batches close at <time value={@2026-12-25T17:00Z}>5 PM UTC</time>.</p>
        <section>
          <heading>Cutoffs</heading>
          <list kind="ordered">
            <item>Wire cutoff</item>
            <item>ACH cutoff</item>
          </list>
        </section>
      </article>
    </body>
  </document>
</weft>
```

This file has no actions, so a conforming client renders it with the script engine switched off.

### Modules and imports

```
<import names="Counter, Badge" from="./ui.weft" />
<import names="Chart" from="weft://pkg/charts@2.1.0" integrity="sha256-9f2c…" />
```

Relative imports resolve against the importing file. Remote imports must carry an integrity hash, so a module is identified by its content and can be cached forever. Circular imports are allowed between types and forbidden between components’ initial state.

## Components and the Elm model

A component is a function from props and state to a view, plus an update function that turns one message into the next state, a list of commands and a list of outgoing events.

```latex
\mathrm{update} : (\mathit{Msg}, \mathit{State}, \mathit{Props}, \mathit{Uses}) \to (\mathit{State}', [\mathit{Cmd}], [\mathit{Event}])
```

```latex
\mathrm{view} : (\mathit{Props}, \mathit{State}, \mathit{Derived}, \mathit{Uses}) \to \mathit{Tree}
```

The blocks of a component map onto those two functions.

| Block | Holds | Rules |
| --- | --- | --- |
| `props` | Inputs from the parent: `name: Type = default` | Read-only inside the component; required when no default |
| `state` | Private model: `name: Type = init` | Initialized once at mount; changed only by actions |
| `derived` | Computed values: `name: Type = expr` | Pure; recomputed only when what it reads changes |
| `uses` | Stores this component reads: `cart: Cart` | Read freely; changed only by sending the store a message |
| `events` | Messages sent up to the parent: `changed(value: int)` | Raised with `emit` |
| `template` | The view | Pure; may read props, state, derived, uses |
| `style` | Scoped styles | Reach only this template |
| `actions` | The update function, one handler per message | Pure; may write state, return commands, emit events |
| `subscriptions` | Long-lived inputs (timers, sockets, URL) | A function of state, diffed by the runtime |
| `script` | Local helper functions and types | Pure Weft Script |

### Messages

The `actions` block defines the component’s message type: every handler name is a variant, and its parameters are the payload. `increment` and `setTo(n: int)` together declare the union `increment | setTo(int)`. A template can only dispatch messages from this union, so a typo in `on:click` is a compile error.

### Action grammar

```
actions  = { action } ;
action   = name [ "(" params ")" ] "=>" body ;
body     = stmt | "{" { stmt } "}" ;
stmt     = assign | let | do | emit | cancel | reply | if | match ;
assign   = place op expr ;                  (* op: = += -= *= /= ++= *)
place    = field { "." field | "[" expr "]" } ;
let      = "let" name "=" expr ;
do       = "do" expr [ "->" msg ] [ "as" name ] ;
emit     = "emit" name "(" args ")" ;
cancel   = "cancel" name ;
reply    = "reply" expr ;                   (* workers only *)
```

### Action semantics

1. The runtime takes a copy-on-write draft of the component’s state.
2. Statements run in order. Assignments write to the draft, and later statements read the draft, so `count += 1; doubled = count * 2` behaves as written.
3. `do` records a command and `emit` records an outgoing event. Neither runs yet.
4. When the body finishes, the draft replaces the state in one step, then commands start and events are queued to the parent.
5. If the body traps (an integer overflow, a failed `expect`), the draft is thrown away, no command runs and the runtime delivers an `@error` message to the component, or reports it to devtools if there is no handler.

So `count += 1` is not mutation. It is sugar for returning `{ ...state, count: state.count + 1 }`, and the compiler lowers it to exactly that. Authors write the clear version; the semantics stay Elm’s.

Assigning to a prop, a derived value or a store field is a compile error. Actions can’t read the clock, randomness or the network, because Weft Script has no functions that do; those arrive as message payloads.

### Lifecycle messages

Three optional handlers use reserved names. `@mount` runs once after the first render. `@props(previous: Props)` runs when the parent passes new props, which is how state can follow a prop on purpose. `@error(e: Fault)` handles a trapped action. There is no unmount handler: the runtime cancels a component’s commands and subscriptions when it leaves the tree.

### Events up, props down

```
<component name="Stepper">
  <props> value: int, step: int = 1 </props>
  <events> changed(value: int) </events>
  <template>
    <button on:click="down">−</button>
    <output>{value}</output>
    <button on:click="up">+</button>
  </template>
  <actions>
    up   => emit changed(value + step)
    down => emit changed(value - step)
  </actions>
</component>

<!-- in a parent -->
<Stepper value={qty} on:changed="setQty(event)" />
```

The parent owns `qty`; the child reports intent. An event becomes a message in the parent’s union, so the parent’s handler is checked against the event’s payload type.

### Stores

A store is a component with no template. It holds state that several components share, and it changes only through its own actions.

```
<store name="Cart">
  <state> lines: Line[] = [] </state>
  <derived> total: decimal = lines.sum(l => l.price * l.qty) </derived>
  <actions>
    add(p: Product) => lines ++= [{ id: p.id, price: p.price, qty: 1 }]
    remove(id: string) => lines = lines.filter(l => l.id != id)
  </actions>
  <persist> local, version: 2 </persist>
</store>
```

A consumer declares `<uses> cart: Cart </uses>`, reads `{cart.total}` in its template and changes it with `do cart.add(product)`. Sending to a store is a command, so it runs after the sender’s action commits and lands in the store’s queue in order. One store instance exists per document unless an ancestor provides its own with `<Cart.provide>`.

## Template language and controls

Templates are pure markup with expressions, typed directives and four control elements; they can describe the view but can never change anything.

### Expressions and directives

| Syntax | Meaning |
| --- | --- |
| `{expr}` in text | Inserts the value as text. Always escaped; there is no raw-markup insertion |
| `attr={expr}` | Sets a typed attribute |
| `on:click="msg"` | Dispatches a message when the event fires |
| `on:input="setName(event.value)"` | Dispatches a message with a payload built from the event |
| `on:keydown.enter="submit"` | Modifier filters the event before it becomes a message |
| `bind:value="name"` | Sugar for `value={name}` plus a compiler-generated `set_name` action |
| `class:active={isActive}` | Adds a class when the expression is true |
| `style:width={w}` | Sets one style property from a typed value |

An `on:` value is a message expression: a handler name, optionally applied to arguments. Arguments are pure expressions that may read `event`, loop variables and component values. The message is built when the event fires and checked against the component’s message union at compile time.

`bind:` only targets state fields and always desugars to a message, so two-way binding exists as a convenience without breaking the one-way data flow.

Rich text that comes from data is a value of type `Rich`, a parsed document fragment with no actions or scripts. `{post.body}` renders it as markup, safely. Injection attacks have no string to exploit.

### Control elements

```
<if test={items.isEmpty()}>
  <p>Nothing yet.</p>
<elif test={loading} />
  <Spinner />
<else />
  <each item in={items} key={item.id} index="i">
    <Row item={item} position={i} />
  </each>
</if>

<match on={status}>
  <case Idle>Ready</case>
  <case Loading>Loading…</case>
  <case Failed(reason)>Could not load: {reason}</case>
  <case Loaded(rows)><Table rows={rows} /></case>
</match>
```

- `each` requires `key` unless the list is a literal. Keys give identity, so moving a row moves its child state with it.
- `match` is checked for exhaustiveness against the union. Adding a variant breaks every view that forgot it.
- There is no `await`: data that is still loading is a state value like `Loading`, so the view always has something to show.

### Slots

A component places children with `<slot />` or `<slot name="footer" />`. A slot can pass values back to the parent’s content, as in `<slot name="row" item={item} />`, and the parent writes `<fill name="row" let:item>…</fill>`. Filled content keeps the parent’s scope and styles.

### No imperative handles

There are no element references. Focus, scroll and selection are commands: `do ui.focus("search")` or `do ui.scrollTo("row-42")`, where the string is an `id` that is unique within the component. Ids are scoped to their component, so two instances never collide.

### Controls

Controls are standard-library components with a fixed value type, events, parts and keyboard behavior. Every control is fully styleable through its parts, so nobody rebuilds a select from divs.

| Control | Value type | Main events | Parts |
| --- | --- | --- | --- |
| `button` | none | `click` | `label`, `icon` |
| `input type="text" \| "email" \| "url" \| "search" \| "password"` | `string` | `input`, `change` | `field`, `prefix`, `suffix`, `error` |
| `input type="int" \| "float" \| "decimal"` | the named number type | `input`, `change` | `field`, `stepper`, `error` |
| `input type="date" \| "time" \| "instant"` | `date`, `time`, `instant` | `change` | `field`, `picker`, `error` |
| `textarea` | `string` | `input`, `change` | `field`, `error` |
| `checkbox`, `switch` | `bool` | `change` | `box`, `thumb`, `label` |
| `radio-group` with `option` | the option value type | `change` | `option`, `indicator` |
| `select` with `option` | `T` or `T[]` | `change`, `search` | `trigger`, `list`, `option` |
| `combobox` | `T` | `input`, `change` | `field`, `list`, `option` |
| `slider` | number type | `input`, `change` | `track`, `range`, `thumb` |
| `file` | `File[]` | `change` | `drop-zone`, `list` |
| `dialog`, `popover`, `menu` | `bool` open | `open`, `close` | `surface`, `backdrop` |
| `tabs`, `disclosure` | selected key or `bool` | `change` | `tab`, `panel`, `summary` |
| `progress`, `meter` | number type | none | `track`, `fill` |

Rules every control follows:

- **Labels are required.** A control needs `label="…"` or an enclosing `label` element. Missing labels fail `weft check`.
- **States are selectable.** `:checked`, `:open`, `:invalid`, `:disabled`, `:focus-visible` and `:pressed` work in style blocks.
- **Keyboard behavior is fixed.** Each control implements its ARIA pattern (roving focus in `radio-group`, typeahead in `select`, focus trap in `dialog`) in the engine, not in author code.
- **Values are typed.** An `input type="decimal"` yields a `decimal`, never a string to parse.

### Forms

```
<form as={Signup} on:submit="register(event.values)">
  <input name="email" type="email" label="Email" required />
  <input name="seats" type="int" label="Seats" min="1" max="50" />
  <button type="submit">Create account</button>
</form>
```

`as={Signup}` binds the form to a record type. Each `name` is checked against the record’s fields and their types, `event.values` arrives as a `Signup`, and the form won’t submit while any field is invalid. Validation comes from the types and constraint attributes, so the same rules run on the server.

## Layout model

Layout has four modes (flow, stack, grid and layer), one constraint-passing algorithm, logical directions only, and no margins.

### Algorithm

Layout passes constraints down and sizes up, and the parent places its children. Each element receives a minimum and maximum inline and block size, picks a size within them, and reports it to its parent. Intrinsic sizes (`min-content`, `max-content`) are measured bottom-up first, and cached until content or style changes. The result is deterministic, bounded to two passes per subtree, and independent of document order outside the subtree.

### Boxes

- Every box is border-box sized. There is no `box-sizing` property.
- A box has `padding`, `border` and `outline`. There is **no margin**. Space between siblings is the parent’s `gap`; space around content is the box’s own `padding`. A component never pushes on things outside itself, so it lays out the same wherever it is placed.
- Directions are logical: `inline` and `block`, `start` and `end`. The writing mode and direction come from the content’s `lang`. There is no `left`, `right`, `top` or `bottom`.

### Modes

| `display` | Lays out | Main properties |
| --- | --- | --- |
| `flow` | Text and inline content into lines; block children stacked | `gap` (default `1lh`), `text-wrap`, `text-align` |
| `stack` | Children along one axis | `axis: block` (default) or `inline`, `gap`, `align`, `distribute`, `wrap`; children take `grow`, `shrink`, `basis` |
| `grid` | Children into tracks | `columns`, `rows`, `areas`, `gap`, `subgrid`; children take `area`, `column`, `row` |
| `layer` | Children on top of each other in one cell | `place` on each child; paint order is source order |
| `none` | Nothing | Removes the box and its subtree from layout and the accessibility tree |

`flow` is the default for text elements and `stack` for everything else. The Counter example’s `display: stack; gap: 1rem` is therefore a vertical stack with 1rem between children, exactly as written.

`layer` replaces most absolute positioning: badges on avatars, captions over images and loading overlays are children in one cell, aligned with `place: end end`. Nothing leaves the flow, so nothing overlaps by accident.

### Sizing

`inline-size` and `block-size` take a length, a percentage of the container, `fit`, `fill`, `min-content` or `max-content`, each with `min-` and `max-` variants. Units are `px` (the reference pixel), `rem`, `em`, `ch`, `lh`, `%`, `fr` in grids, and container units `cqi` and `cqb`.

### Anchors, overlays and stickiness

Popovers, menus, tooltips and dialogs render in a top layer above the document, so no `z-index` contest exists. They position against an anchor declared in style:

```
menu::part(surface) {
  anchor: trigger;
  place: block-end start;
  fallback: flip-block, flip-inline;
}
```

`position: sticky` works inside any scroll container. These two cover what the real web needed `position: absolute` and `fixed` for.

### Scrolling

`overflow` is `visible`, `clip`, `scroll` or `auto`. A scroll container supports `snap`, `scroll-padding` and scroll anchoring by default, so content loading above the viewport doesn’t shift what the reader sees.

### Responsive design

Components respond to their container, never the window:

```
<style>
  section { display: grid; columns: 1fr; gap: 1rem; }
  @container (inline-size > 40rem) {
    section { columns: 16rem 1fr; areas: "nav main"; }
  }
  @prefers (motion: reduce) { * { transition: none; } }
</style>
```

A container query reads the constraint the parent passed down, not the container’s final size, so every element can be queried with no opt-in and no layout cycle is possible. User preferences (`motion`, `contrast`, `scheme`, `transparency`) are queried with `@prefers`; output type with `@output (print)`. There are no viewport media queries.

### Text

Line breaking follows Unicode UAX 14, bidirectional text UAX 9, and hyphenation follows `lang`. `text-wrap: balance` and `pretty` are standard, the default `line-height` is 1.4, and font fallback is per character across the declared font stack.

## Styling and cascade

Style syntax stays close to CSS because that part worked; scope, cascade order and inheritance are rebuilt so that no rule can reach where its author didn’t intend.

### Syntax

A style block is a list of rules, `selector { property: value; }`, with nesting through `&`, comments as `/* */`, and arithmetic without `calc()` (`padding: $space.2 * 2`). Every property has a type. A value that doesn’t fit the type is a compile error, never a silently dropped declaration. There is no `!important`.

### Selectors

| Kind | Examples |
| --- | --- |
| Element and component | `button`, `heading`, `Ui.Card` |
| Class, id, attribute | `.primary`, `#total`, `[disabled]` |
| State | `:hover`, `:focus-visible`, `:checked`, `:open`, `:invalid`, `:entering`, `:leaving` |
| Logic and structure | `:is()`, `:not()`, `:has()`, `:first`, `:last`, `:nth(2n+1)` |
| Combinators | descendant (space), child (`>`), sibling (`+`, `~`) |
| Boundaries | `:host` (this component’s own box), `Child::part(name)` (a part a child exposes) |

### Scope

A component’s style block matches only elements its own template created. It can’t reach into a child component, and a parent’s slotted content keeps the parent’s styles. The compiler stamps each element with its component’s scope, so scoping costs nothing at run time.

A component has two doors for outside styling, both explicit: its host box, which a parent styles with the component’s name (`Counter { padding: 1rem }`), and the parts it marks with `part="name"`. Everything else is private.

### Cascade

Declarations are resolved in five layers. A later layer wins over an earlier one; inside a layer, the later rule in source order wins. Specificity doesn’t exist.

1. **Engine defaults.** The standard’s built-in look for elements and controls.
2. **Theme.** Tokens and element defaults from the document’s `theme`.
3. **Component.** The component’s own style block.
4. **Instance.** The parent’s rules for this component’s host and parts, then `style:` directives on the element.
5. **User.** The reader’s settings for a fixed list of accessibility properties: minimum font size, line spacing, forced colors, reduced motion and focus indicators.

Layer 5 is why reduced motion and large text work everywhere without every author remembering them. `weft check` flags any rule that a later rule in the same layer always overrides.

### Inheritance

Only typography, color and tokens inherit: `font-*`, `line-height`, `letter-spacing`, `color`, `text-align`, `text-wrap`, `accent`, `direction` and every token. They inherit through component boundaries, so text looks consistent; layout and box properties never inherit.

### Tokens and themes

```
<theme name="ledger">
  color.ink:    oklch(22% 0.02 260)
  color.accent: oklch(62% 0.19 255)
  space.2:      0.5rem
  radius.md:    8px
  font.body:    font("Inter", from: "./inter.woff2", integrity: "sha256-…"), system-ui
</theme>
```

Tokens are typed (`color`, `length`, `font`, `duration`, `number`) and referenced as `$color.accent`. Any rule can redefine a token for its subtree (`aside { $color.accent: $color.warn; }`), which is how dark mode, brand variants and density settings work. A template can set a token from state with `style:$color.accent={tone}`.

Colors default to OKLCH, with `rgb()`, hex, `color-mix()` and `light-dark()` available. The engine picks the light or dark value from `@prefers (scheme)` unless the theme pins one.

### Motion

`transition` and `@keyframes` work as in CSS. Elements created or removed by `if` and `each` pass through `:entering` and `:leaving`, and the runtime keeps a leaving element in the tree until its transition ends, so exit animations need no script. Under reduced motion, layer 5 sets durations to zero unless the rule marks the animation `essential`.

### The Counter’s style, resolved

`section { display: stack; gap: 1rem; }` makes the section a vertical stack with 1rem between the heading, output and buttons. `output { font-size: 2rem; }` sets the number’s size, which a reader’s minimum font size can raise but never lower. Neither rule can touch another component’s `section` or `output`.

## Reactivity and the update/render cycle

The runtime processes one message at a time to completion, then renders at most once per frame from the committed state, so the screen never shows a half-applied change.

*Diagram: Every change runs through one pure update, then one render per frame (update/render cycle · 7 steps, 2 loops)*

Message queue · one at a time, FIFO\
Action · pure; edits a draft\
Commit state · one atomic swap\
Commands · run in parallel\
Dirty bindings · dependency masks\
Render · once per frame\
Screen · what the reader sees\
Command results and subscription ticks return as messages\
changed fields\
input events

The action is the only place logic runs; everything else in the loop belongs to the runtime.

### The cycle, step by step

1. A click, a command result, a subscription tick or a message to a store becomes a message and joins the document’s queue.
2. The runtime takes the oldest message and routes it to its component instance or store.
3. The action runs on a draft of that instance’s state (see Components).
4. The draft is committed in one swap. The runtime records which state fields were assigned and compares each with its old value.
5. Derived values and template bindings whose dependencies intersect the changed fields are marked dirty.
6. The action’s commands start. Its emitted events and store messages join the back of the queue, in the order the action produced them.
7. Steps 2 to 6 repeat until the queue is empty or the frame budget is spent, with input messages always taken first.
8. The renderer applies the dirty bindings to the retained tree, then restyles, relays out and paints only what changed.

### Ordering guarantees

- Messages are handled in queue order, and one handler never interleaves with another.
- Rendering happens only between messages, never during one.
- The messages an action causes are queued in the order it caused them, so a log of messages replays to the same states on any conforming engine.

### Fine-grained updates without a virtual DOM

The compiler knows which fields every template expression reads. `{count}` reads `count`; `<heading>{label}</heading>` reads `label`. Each field of a component gets a bit, and each binding carries a mask of the bits it reads. After a commit the runtime intersects the changed-field mask with each binding’s mask and updates only the hits. A counter click touches one text node; nothing is diffed.

Lists use keyed reconciliation inside `each`, so only inserted, removed or moved rows do work. Values are immutable persistent structures, so most change checks are a pointer comparison.

### Derived values

Derived values are memoized and lazy. One is recomputed only when a field it reads has changed and something reads it. A derived value that reads itself, directly or through others, is a compile error.

### Props and subscriptions

When a parent’s commit changes a prop, the child’s bindings on that prop are marked dirty and its `@props` handler runs, if it has one. After each commit the runtime re-evaluates the `subscriptions` block of affected components and diffs the result by key: a new timer starts, a removed socket closes, an unchanged one stays.

### Typing without lag

A control’s displayed value is the state it was given, so text inputs stay in sync with the model. To keep typing smooth, the engine holds the in-progress edit (including IME composition) inside the control and sends it as an `input` message. Input messages are handled before the next frame, so the round trip never shows as lag.

## Interaction and events

Input becomes typed events, events become messages, and every decision the engine must make at the moment of input (cancel a default, stop propagation) is declared in markup, so script never blocks scrolling or typing.

### Event types

| Family | Events | Payload highlights |
| --- | --- | --- |
| Activation | `click`, `double-click`, `context` | Fires for mouse, tap, pen, and Enter or Space on a focused control |
| Pointer | `press`, `release`, `move`, `enter`, `leave` | `kind` (mouse, touch, pen), position, pressure, buttons, modifiers |
| Keyboard | `keydown`, `keyup` | `key`, `code`, `repeat`, modifiers |
| Text | `input`, `change` | Typed `value` of the control |
| Focus | `focus`, `blur`, `focus-within` | Where focus came from |
| Gesture | `swipe`, `pinch`, `rotate`, `long-press` | Direction, scale, angle |
| Scroll and size | `scroll`, `scroll-end`, `resize`, `appear`, `disappear` | Offsets, container size, visible ratio |
| Drag | `drag-start`, `drag-over`, `drop` | Typed `data`, or `File[]` from the system |

### Propagation

An event goes to the target’s handler. If the target has none, it bubbles to ancestors inside the same template and stops at the component boundary. The first handler found takes it, and propagation ends there unless the handler adds `.pass`. There is no capture phase. A component’s internal events never leak to its parent; only events declared in `<events>` cross, as messages.

### Default actions

Following a link, submitting a form, editing text, scrolling and opening the context menu are default actions. Because handlers run later as queued messages, the engine decides about the default at dispatch time from the markup alone: `on:submit.prevent="save"` cancels submission, and a plain `on:submit="save"` lets it proceed. Scrolling can’t be cancelled by a handler at all, so there are no passive-listener problems.

### Modifiers

- `.prevent` cancels the default action. `.pass` lets the event keep bubbling. `.once` removes the binding after one use. `.self` ignores events from descendants.
- Key filters: `.enter`, `.escape`, `.space`, `.arrow-up`, and chords like `.mod+s`, where `mod` is Command on macOS and Control elsewhere.
- Rate limits: `.debounce(300ms)` and `.throttle(16ms)` run in the engine on its clock, which tests replace with a virtual clock.

### Shortcuts

```
<shortcuts>
  mod+k   -> openSearch
  escape  -> closePanel
  global mod+/ -> showHelp
</shortcuts>
```

Shortcuts are active while focus is inside the component; `global` makes one document-wide. Conflicts between active shortcuts are reported by devtools and `weft check`.

### Focus

Tab order is document order. There is no `tabindex`. Elements that should take focus without being controls declare `focusable`. A `focus-group` gives arrow-key navigation to toolbars, grids and lists, and `inert` removes a subtree from focus and the accessibility tree. Dialogs trap focus and return it on close. Focus rings show for keyboard users by default, and authors restyle them through `:focus-visible` but can’t remove them, because layer 5 owns the focus indicator.

### Drag and drop

`draggable={card}` makes an element carry a typed value. A drop target declares `accepts={Card}` and handles `on:drop="moved(event.data)"`, where `event.data` is a `Card`. Files dragged from the operating system arrive as `File[]` on targets that accept `File`.

### Routing

```
<routes>
  "/"              -> Home
  "/accounts/:id"  -> Account(id: string)
  "/search?q"      -> Search(q: string?)
  _                -> NotFound
</routes>
```

A document’s `routes` block maps URL patterns to components, and path and query parameters become typed props. Links use typed constructors, `<link to={Account(id: acct.id)}>`, so a broken internal link fails the build. Actions navigate with `do nav.push(Search(q: term))`, and `nav.changes` is a subscription. Back, forward and scroll restoration are handled by the engine. The URL is always derived from route values, so it stays a faithful, shareable address of the view.

### Clipboard and selection

Clipboard writes are commands (`do clipboard.write(text)`). Reading the clipboard happens only through a paste event the reader started, so a page can never read it silently.

## Execution

The standard’s script language is **Weft Script**: TypeScript-shaped syntax on a small, sound, pure, expression-first core that compiles to WebAssembly, with Wasm components as the way in for any other language.

### Why not TypeScript

TypeScript’s syntax is the right starting point, and Weft Script borrows it. Its semantics are the problem.

| Candidate | Keeps actions pure | Sound types | What a Rust engine must ship | Familiar to web authors |
| --- | --- | --- | --- | --- |
| TypeScript | No: `fetch`, `Date.now`, `Math.random` and globals are everywhere | No: `any`, casts and bivariance let wrong types through | A full JavaScript engine plus a type checker defined only by `tsc`’s behavior | Very |
| Elm | Yes | Yes | A new compiler; Elm’s own is Haskell and closed to extension | Low |
| Raw Wasm only | Depends on imports | Only at the module boundary | wasmtime | No: nothing to write by hand or view as source |
| **Weft Script** | **Yes, by construction** | **Yes** | **A parser, checker and bytecode VM of modest size, plus wasmtime** | **High: it reads like TypeScript** |

The deciding facts: the Elm architecture only pays off if actions are truly pure, server snapshots and replay only work if types can be trusted when decoding data, and a Rust engine shouldn’t have to embed V8. TypeScript remains usable for heavy code by compiling it to a Wasm component, the same as Rust or Go.

### Types

| Type | Meaning |
| --- | --- |
| `bool` | true or false |
| `int` | 64-bit signed integer; overflow traps |
| `float` | IEEE 754 double; `number` is accepted as an alias |
| `decimal` | 128-bit exact decimal, for money and quantities |
| `string`, `bytes` | UTF-8 text; raw bytes |
| `instant`, `date`, `time`, `duration` | Points and spans in time, never raw numbers |
| `url`, `Rich`, `File` | Built-in domain types |
| `T[]`, `Map<K, V>`, `Set<T>` | Persistent immutable collections |
| `{ a: T, b: U }` | Structural record |
| `T?` | Optional; `none` or a value. There is no null or undefined |
| `Result<T, E>` | `ok(value)` or `err(error)` |
| `type Status = Idle \| Loading \| Failed(string)` | Nominal tagged union |
| `Cmd<T>` | A described effect that yields a `T` when the runtime runs it |

Numbers never convert silently, with one exception: `int` widens to `decimal` because that loses nothing. `"1" + 1` is a type error.

### Syntax at a glance

```
<script>
  type Line = { id: string, price: decimal, qty: int }

  fn subtotal(lines: Line[]): decimal =>
    lines.sum(l => l.price * l.qty)

  fn parseAmount(text: string): Result<decimal, string> =>
    match decimal.parse(text) {
      some(d) if d >= 0d => ok(d),
      _                  => err("Enter an amount of zero or more"),
    }

  fn label(s: Status): string => match s {
    Idle      => "Ready",
    Loading   => "Loading…",
    Failed(m) => `Could not load: ${m}`,
  }
</script>
```

- Literals: `42`, `3.5`, `19.99d`, `"text ${x}"`, `@2026-12-25T17:00Z` (instant), `@2026-12-25` (date), `250ms`, `[1, 2]`, `{ a: 1 }`, `#{ "key": value }` (map).
- `if` and `match` are expressions. Patterns cover unions, records, lists, literals and guards, and matches are checked for exhaustiveness.
- Methods are resolved statically on the value’s type (`items.map(f)` is `List.map(items, f)`), and `|>` pipes a value into a function.
- `?` after a `Result` returns its error early. There are no exceptions.
- There are no classes, `this`, `new`, prototypes, `var`, getters, or implicit coercions.

### Purity and effects

No Weft Script function performs I/O. The runtime modules (`http`, `time`, `random`, `storage`, `nav`, `ui`, `clipboard`, `socket`) only build `Cmd` values. `http.get<Item[]>("/api/items")` returns a `Cmd<Result<Item[], HttpError>>`, and nothing happens until an action does `do` with it and the runtime runs it. The checker requires the target message of `do … -> msg` to accept the command’s result type.

### Determinism

- Floating point follows IEEE 754 with canonical NaNs, and math functions come from a specified software library, so results match bit for bit across engines.
- Map and set iteration order is insertion order.
- Each action runs under an instruction budget (fuel). Running out traps the action and rolls back its draft, so an infinite loop can’t freeze a page.

### Wasm components

```
<import names="tokenize, score" from="./search.wasm" integrity="sha256-…" />
```

A Wasm component is described by a WIT interface whose types map onto Weft Script types. Components called from actions, templates or derived values must import nothing from the host, which the engine verifies at load, so they are pure by construction. Components that need effects can only run inside a `worker`, where their effects are commands like everyone else’s.

### Compilation and hot reload

The compiler lowers Weft Script to a typed IR, then to bytecode for the reference interpreter or to Wasm for production builds. Because state is plain typed data, hot reload keeps every component’s state across edits; when a state type changes, the dev server applies a migration the author writes or resets that component and says so.

## Concurrency

UI logic is single-threaded and deterministic, while effects run in parallel: each document is one process with one mailbox, commands run concurrently and report back as messages, and heavy work lives in supervised workers. Anyone who knows Erlang/OTP will recognize the shape.

### Commands

| Module | Commands (each returns a `Cmd`) |
| --- | --- |
| `http` | `get<T>`, `post<T>`, `put<T>`, `patch<T>`, `delete<T>`, `stream<T>` |
| `time` | `now`, `after(duration)`, `zone` |
| `random` | `int(range)`, `float()`, `uuid()`, `bytes(n)` |
| `storage` | `get<T>(key)`, `set(key, value)`, `remove(key)` |
| `nav` | `push(route)`, `replace(route)`, `back()` |
| `ui` | `focus(id)`, `scrollTo(id)`, `announce(text)` |
| `clipboard`, `share`, `notify` | Writes and system sheets, each behind a capability |
| stores and workers | `cart.add(item)`, `indexer.send(msg)` |
| server functions | Any function in a `server` block (see Data) |
| combinators | `Cmd.all([…])`, `Cmd.sequence([…])`, `.timeout(d)`, `.retry(n, backoff: d)` |

Combinators build bigger command values; they don’t run anything. `http.get<Quote>(url).timeout(5s).retry(3, backoff: 200ms)` is one value an action can return.

### Lifetimes and cancellation

Every command belongs to the component instance that issued it. When the instance leaves the tree, its commands are cancelled and any late results are dropped, which is structured concurrency with no cleanup code.

`do … as name` gives a command a name inside its instance, and a policy decides what happens when the same name is issued again while one is running:

- `as lookup` or `as lookup latest` (default): cancel the running one, start the new one.
- `as lookup first`: ignore the new one until the running one finishes.
- `as lookup queue`: start the new one after the running one finishes.

`cancel lookup` stops it outright. Race conditions such as an old search result overwriting a newer one can’t happen under `latest`.

### Example: search with debounce and cancellation

```
<component name="AccountSearch">
  <script>
    type SearchState = Idle | Loading | Loaded(Hit[]) | Failed(string)
  </script>
  <state>
    query: string = ""
    results: SearchState = Idle
  </state>
  <template>
    <input type="search" label="Search accounts" value={query}
           on:input="typed(event.value)" />
    <match on={results}>
      <case Idle />
      <case Loading><Spinner /></case>
      <case Loaded(hits)><HitList hits={hits} /></case>
      <case Failed(reason)><p>Search failed: {reason}</p></case>
    </match>
  </template>
  <actions>
    typed(q: string) => {
      query = q
      if q.isEmpty() { results = Idle; cancel wait; cancel lookup }
      else { do time.after(250ms) -> settled(q) as wait }
    }
    settled(q: string) => {
      results = Loading
      do http.get<Hit[]>(`/api/accounts?q=${q.urlEncode()}`) -> found as lookup
    }
    found(r: Result<Hit[], HttpError>) => results = match r {
      ok(hits) => Loaded(hits),
      err(e)   => Failed(e.message),
    }
  </actions>
</component>
```

The field updates on every keystroke, so typing never lags. The timer restarts with each keystroke because `wait` uses the default `latest` policy, and only a pause of 250ms reaches the network. A slow earlier request can’t overwrite a newer one because `lookup` cancels it.

### Subscriptions

```
<subscriptions>
  if running { time.every(1s) -> tick }
  socket.messages<Trade>(feedUrl) -> traded
  nav.changes -> routeChanged
</subscriptions>
```

Subscriptions are a pure function of state. After each commit the runtime re-evaluates them and diffs by identity, so `running = false` stops the timer with no unsubscribe call.

### Workers

```
<worker name="Indexer" restart="transient" max-restarts="3 per 1m">
  <state> index: Index = Index.empty() </state>
  <actions>
    build(docs: Doc[]) => index = Index.from(docs)
    query(q: string) => reply index.search(q)
  </actions>
</worker>
```

A worker is an actor with its own state, actions and mailbox, running on its own thread. It has no template and shares no memory. A component talks to it with `do indexer.query(term) -> hits`, and `reply` in the worker becomes the `hits` message back at the sender. Large `bytes` values move between threads by transfer, without copying.

Workers are supervised. If a worker’s action traps, the engine restarts it with fresh state according to its policy (`permanent`, `transient` or `never`) and sends `@workerDown(name, reason)` to the document so the UI can say what happened. Workers are also the only place Wasm components with effects may run.

## Rendering pipeline

Rendering is a retained, incremental pipeline driven by the display’s refresh, and the server runs the same runtime so a page can arrive painted and resume without replaying anything.

### Stages

1. **Fetch and verify.** Resolve the module graph, check integrity hashes, read the capability manifest.
2. **Parse.** Build a lossless syntax tree, then the AST. Production servers send precompiled bundles (`.weftc`), so clients usually skip this and the next stage.
3. **Check.** Types, accessibility rules and capability use.
4. **Instantiate.** Mount the root, evaluate initial state, and build the element tree by cloning each template’s static skeleton and attaching its bindings.
5. **Style.** Resolve the five layers for each element. Computed styles are cached by scope, matched rules and state flags, and recomputed only where a class, state or token changed.
6. **Layout.** Run the constraint pass over dirty subtrees only.
7. **Paint.** Record a display list per surface. Surfaces exist only for the top layer, scroll containers, transforms, opacity and `layer` stacks.
8. **Composite.** The GPU composites surfaces. Scrolling and transform or opacity animations run on the compositor thread, so they stay smooth while the message loop works.
9. **Accessibility.** The accessibility tree updates in the same pass from element semantics, so it is never out of date with the screen.

### Frames

Each frame the engine handles input messages first, then other queued messages until its budget is spent, then renders. An action that runs past its fuel budget traps instead of stalling the frame. Layout shift is prevented at the source: `image` and `video` must declare an `aspect` or ship intrinsic dimensions in the bundle manifest, and images below the fold load lazily by default.

### Server snapshots and resumption

The server runs the same runtime crate as the client. For a request it mounts the document, runs `@mount` handlers and the commands they start (within a deadline), and sends a snapshot:

- the rendered element tree, as markup the client can paint at once,
- the state of every component instance and store, in the canonical binary encoding,
- the commands still running, which the client reissues.

The client paints the tree, restores the state, attaches bindings from the compiled templates and starts listening. No action runs twice and nothing is re-rendered to rebuild state. Hydration in the real web’s sense doesn’t exist, because state is plain typed data rather than something hidden in closures.

### Streaming

```
<defer fallback={<Spinner />}>
  <StatementHistory account={id} />
</defer>
```

The server sends the page with the fallback, then streams each deferred region’s tree and state when its commands finish. The client swaps each region in place.

### Tiers and targets

- **Tier 0, documents.** No actions: parse, style, layout and paint only. No script engine is loaded, which suits crawlers, readers, e-ink and low-end devices.
- **Tier 1, applications.** The full runtime.
- **Targets.** The layout tree is abstract, so a conforming engine may paint to a GPU, a software rasterizer, a printer (`@output (print)` with a page model) or a terminal grid. Tests use a headless target with a deterministic rasterizer.

## Data, networking and storage

Every byte that crosses a boundary (network, server, disk) is decoded into a declared type at the edge, so code inside a component only ever sees valid values.

### Transport

Weft keeps HTTP’s semantics (methods, status codes, headers, caching) over QUIC. A server sends `application/weft` source or an `application/weftc` precompiled bundle, chosen by content negotiation. Modules imported with an integrity hash are cached permanently, because their content can’t change.

### Typed requests

`http.get<Rate[]>(url)` decodes the response body into `Rate[]` and yields `err(DecodeError)` on any mismatch, never a half-valid object. Two encodings are standard:

| Encoding | Media type | Used for |
| --- | --- | --- |
| Typed JSON | `application/json` | Talking to existing APIs. Decimals travel as strings, instants as RFC 3339, unions as `{"$": "Tag", …}` |
| Canonical binary | `application/weft-data` | Snapshots, server functions, storage and workers. A deterministic CBOR subset with tags for Weft types |

The canonical encoding is byte-for-byte stable for equal values, so it can be hashed, signed and used as a cache key.

### Server functions

```
<server>
  fn transfer(from: AccountId, to: AccountId, amount: decimal): Task<Result<Receipt, TransferError>> {
    if amount <= 0d { return err(InvalidAmount) }
    // Ledger.post checks the balance inside the same transaction that posts the entries
    let result <- db.tx(Ledger.post(from, to, amount))
    result
  }

  fn rates(): Task<Rate[]> = native("fx::current_rates")
</server>
```

A `server` block holds functions that run only on the server. Their bodies are `Task` values: each `<-` step runs a server command (`db`, `http`, `secrets`, `log`) and binds its result, so effects stay explicit even on the server. `native("…")` binds a function to a handler written in Rust and registered with the server, which is how existing services plug in.

The compiler splits the module: server code and its dependencies never ship to the client. The client calls `do server.transfer(a, b, amt) -> transferred`, the call travels in the canonical encoding to a generated endpoint, and the result arrives as the `transferred` message with its declared type. There is no hand-written API layer to drift out of sync.

### Credentials

Nothing is sent ambiently. A session is a `credential` the document holds, attached only to requests for its own origin or for hosts its manifest lists. Requests from other sites can’t carry it, so cross-site request forgery has nothing to forge.

### Forms without script

`<form as={Signup} action={server.register}>` submits to a server function even on a Tier 0 page with no runtime. The engine encodes the form as a `Signup` and renders the document the server returns. With the runtime present, the same form submits as a command instead. One declaration covers both.

### Persistence

```
<store name="Drafts">
  <state> items: Draft[] = [] </state>
  <persist> local, version: 3 </persist>
  <migrate from="2"> items = old.items.map(d => { ...d, tags: [] }) </migrate>
</store>
```

- `persist` saves a store’s state in the canonical encoding after each commit and restores it at mount. Scopes are `session` (this tab) and `local` (this device), within a per-origin quota.
- Every persisted store has a version. Loading older data runs the `migrate` blocks in order; data that can’t be migrated is set aside and reported, never loaded half-decoded.
- Larger data uses `storage.collection<T>(name)` with indexed queries, all as commands.

### Live data

`socket.messages<T>(url)` and `http.stream<T>(url)` are subscriptions that decode each frame into `T`. Reconnection with backoff is built in, and each reconnect is delivered as a message so the UI can show it.

### Caching

Commands carry HTTP cache semantics (`.cache(maxAge: 60s)`, `.revalidate()`). A response the cache serves still arrives as a normal message, so components don’t know or care whether it came from the network.

## Security and capabilities

A document can do only what its manifest declares and the reader allows, and because every effect is a typed command, the checker can prove what a document might do before it runs.

### Capability manifest

```
<meta>
  title: "Payments"
  capabilities: {
    net: ["api.example.com", "fx.example.com"],
    storage: local(quota: 50MB),
    clipboard: write,
    camera: ask,
    notify: ask,
  }
</meta>
```

- Network access to listed hosts and storage within the quota are granted without a prompt.
- `ask` capabilities prompt the reader at first use, in a prompt the engine draws and the page can’t imitate or cover.
- A command that needs an undeclared capability yields `err(NotPermitted)`. Because commands are values with known types, `weft check` finds these statically and fails the build.

### Isolation

Each origin runs in its own process with its own heap. Nothing mutable is shared between origins.

### Embedding other sites

```
<embed src="https://maps.example.com/route.weft" props={{ from: a, to: b }}
       on:selected="pickStop(event)" aspect="16/9" />
```

An embedded component from another origin runs in its own process. Its props and events cross as messages in the canonical encoding, checked against the embed’s declared interface. Neither side can read the other’s tree or state. If the host covers an embed or makes it transparent, the engine disables input to the embed for that frame, so clickjacking doesn’t work.

### No path from strings to code

There is no `eval`, no markup insertion from strings, and no script URL scheme. Templates always escape, `Rich` text is parsed data with no behavior, and URL attributes are typed. An attacker who controls a string can change what text appears, not what runs.

### Supply chain

Remote imports require integrity hashes, and `weft.lock` pins the whole module graph. A changed dependency is a changed hash, which fails loudly instead of running quietly.

### Privacy

- There are no cookies, so there are no third-party cookies. Sessions are credentials scoped to an origin and its declared hosts.
- Pages can’t enumerate installed fonts; they use the fonts they ship or the engine’s standard set.
- Requests carry only the origin as a referrer.
- Actions can’t read the clock, and `time.now` has 1ms resolution, which removes the common timing side channels.

### Resource limits

Each document has a memory limit, a fuel budget per action and a cap on workers. Exceeding a limit traps the offending action or worker, with the normal rollback and supervision behavior, instead of freezing the reader’s device.

## Tooling and testing

Testing is part of the language, not a library: pure actions and commands-as-data mean most tests need no mocks, no browser and no waiting, and every recorded session can become a regression test.

### The `weft` CLI

| Command | Does |
| --- | --- |
| `weft new` | Scaffolds a project with a document, a component, a test and a lockfile |
| `weft fmt` | Formats every block of every file in one canonical style, with no options |
| `weft check` | Types, exhaustiveness, accessibility, capability use, unreachable style rules, unused state |
| `weft test` | Runs `tests` blocks, property tests and snapshots; `--watch` reruns on save |
| `weft serve` | Dev server with hot reload that keeps component state |
| `weft build` | Produces `.weftc` bundles, splits server code out, writes the lockfile |
| `weft replay` | Replays a recorded message log against a snapshot, step by step |
| `weft lsp` | Language server for editors |

### Tests for the Counter

```
<tests for="Counter">
  test "increment adds one" {
    given props { initial: 3 }
    send increment
    expect state.count == 4
  }

  test "renders the label and the count" {
    render Counter(label: "Votes", initial: 2)
    expect heading().text == "Votes"
    click button("Increase")
    expect output().text == "3"
  }

  property "increment then decrement returns to the start" {
    forall start: int in -1000..1000
    given state { count: start }
    send increment
    send decrement
    expect state.count == start
  }
</tests>
```

### Testing effects without mocks

```
<tests for="AccountSearch">
  test "only the settled query reaches the network" {
    send typed("ac")
    send typed("acm")
    expect pending == [time.after(250ms) -> settled("acm") as wait]
    resolve wait
    expect state.results == Loading
    expect commands == [http.get<Hit[]>("/api/accounts?q=acm") -> found as lookup]
    resolve lookup with ok([hit("Acme")])
    expect state.results == Loaded([hit("Acme")])
  }
</tests>
```

- `commands` is what the last action returned; `pending` is everything still running. Both are plain values compared with `==`.
- `resolve name with value` delivers a result for a pending command, so tests control every response and every ordering, including the awkward ones.
- Time is virtual in tests. `advance 250ms` fires timers and debounces deterministically.
- Server functions test the same way, because a `Task` is a sequence of commands: assert the next `db` command, resolve it, continue.

### The test levels

1. **Action tests.** Given state or props, send messages, assert state, commands and emitted events. Microseconds each.
2. **Render tests.** A headless engine renders the component. Queries go by role and label (`button("Increase")`, `input("Search accounts")`), so tests double as accessibility checks. Interactions are `click`, `type into`, `press`, `drag`.
3. **Property tests.** `forall` draws values from generators derived from the types, and shrinks failures to the smallest case.
4. **Snapshots.** Layout-tree snapshots are text and diff cleanly. Pixel snapshots use the deterministic rasterizer, so they match across machines.
5. **Conformance.** The standard ships a conformance suite written as `.weft` tests with expected layout trees and pixels. Every engine, including the Rust reference engine, must pass it.

### Record and replay

Because updates are deterministic, a session is fully described by its starting snapshot and its message log. Devtools can save both as a `.weftlog` file. `weft replay bug.weftlog` reproduces the exact session on any machine, and `weft test --from bug.weftlog` turns it into a regression test that asserts the final state.

### Devtools

- A message timeline with the state before and after each message, and time travel to any point.
- Binding highlights that show which bindings each message updated.
- Layout overlays for stacks, grids, gaps and container queries.
- The accessibility tree beside the visual tree.
- A capability audit listing every command the document can issue.
- Fuel per action and frame budget use.

### Editor support

The language server works across every block in a file: completion from types in templates, go to definition from `on:click="increment"` to its action, rename across template, style and actions, inline type errors, and warnings for style rules that can never apply.

## Rust implementation map

The reference engine is a Cargo workspace in which client, server and test harness share one runtime crate and differ only in the `Host` they plug into it.

*Diagram: One engine runs on client, server and tests; only the host differs (reference engine crates · 4 groups, 14 crates)*

Tools · cli · fmt, check, test, build, replay · lsp · editor support\
Compiler · syntax · lossless tree for every block · types · incremental checking · script · bytecode VM, Wasm output\
Shared engine, identical on every host · runtime · message loop · style · cascade · layout · constraints · render · display lists · data · encodings · a11y · semantic tree\
Hosts, each implementing the Host trait · client · window, network, storage · server · snapshots, server functions · test · virtual clock, headless\
drive the compiler\
bytecode and compiled templates\
each host embeds the same engine

Each box is a crate named `weft-<name>`. Arrows show which crates feed or embed which.

### Crates

| Crate | Owns | Candidate dependencies |
| --- | --- | --- |
| `weft-syntax` | Lexers and parsers for markup and every sublanguage; lossless syntax tree for the formatter and editor | `logos`, `rowan` |
| `weft-types` | Name resolution, type checking, exhaustiveness, capability inference, as incremental queries shared by compiler and language server | `salsa` |
| `weft-script` | Typed IR, bytecode compiler and VM with fuel metering; later Wasm output | `wasm-encoder`, a persistent-collections crate |
| `weft-runtime` | Message queue, instances, drafts and commits, field masks, command bookkeeping, subscriptions, workers and supervision | none beyond the workspace |
| `weft-style` | Style parsing, selector matching, the five-layer cascade, computed-style cache | none beyond the workspace |
| `weft-layout` | Constraint pass; stack and grid, flow and text, layer | `taffy`, `parley` |
| `weft-render` | Display lists, surfaces, GPU and deterministic software rasterizers | `vello`, `wgpu`, `tiny-skia` |
| `weft-a11y` | Accessibility tree from element semantics | `accesskit` |
| `weft-data` | Canonical binary encoding, typed JSON, snapshots | `ciborium`, `serde_json` |
| `weft-client` | Window, input, network, storage, capability prompts | `winit`, `quinn`, `redb` |
| `weft-server` | Bundle serving, snapshots, server-function endpoints, native handlers, Wasm components | `axum`, `tokio`, `wasmtime` |
| `weft-test` | Headless host, virtual clock, role-based queries, test runner | none beyond the workspace |
| `weft-cli`, `weft-lsp` | The `weft` command and the language server | `clap`, `tower-lsp` |

The dependency list is a starting suggestion to check against each crate’s current release before the build.

### The core seam

```rust
/// Everything the runtime needs from its environment.
/// Client, server and tests each implement it; actions never see it.
pub trait Host {
    fn start(&self, owner: InstanceId, name: Option<CmdName>, cmd: Command, reply: Mailbox) -> CmdHandle;
    fn cancel(&self, handle: CmdHandle);
    fn subscribe(&self, owner: InstanceId, sub: Subscription, reply: Mailbox) -> SubHandle;
    fn unsubscribe(&self, handle: SubHandle);
}

pub struct Runtime<H: Host> {
    queue: VecDeque<Envelope>,
    instances: Slab<Instance>,
    host: H,
}

impl<H: Host> Runtime<H> {
    /// Queue a message from input, a command result or a subscription.
    pub fn dispatch(&mut self, msg: Envelope);
    /// Run exactly one message to completion and return what changed.
    pub fn step(&mut self) -> Option<Commit>;
    /// Run messages until the queue is empty or the budget is spent.
    pub fn drain(&mut self, budget: Fuel) -> Vec<Commit>;
}

pub struct Commit {
    pub instance: InstanceId,
    pub changed: FieldMask,       // drives binding and derived invalidation
    pub commands: Vec<Command>,   // handed to Host::start after the swap
    pub events: Vec<Envelope>,    // queued behind existing messages
}
```

`step` is synchronous and deterministic, so the whole runtime can be tested without async code: `weft-test` implements `Host` by recording commands and letting the test resolve them.

### How the spec maps onto the code

| Spec concept | Rust shape |
| --- | --- |
| Component instance | `Instance { state: Value, props: Value, masks: BindingMasks, cmds: SmallVec<CmdHandle> }` in a slab |
| Draft and commit | Persistent `Value` cloned in constant time, edited by the VM, swapped on success |
| Message union | An enum per component generated by the checker; at run time a tag plus a payload `Value` |
| Command | A data enum (`Http`, `Timer`, `Store`, `Worker`, `Server`, …) that `Host::start` matches on |
| Template | A static node skeleton plus a binding table of `(node, slot, expr, mask)` rows |
| Worker | Its own `Runtime` on its own thread, joined by channels, under a supervisor |
| Snapshot | `weft-data` encoding of the instance slab, stores and element tree |

### Suggested build order

1. `weft-syntax` and `weft fmt`, with round-trip tests over every example in this standard.
2. `weft-types` and the `weft-script` VM, until the Counter’s action tests pass headless.
3. `weft-runtime` with the test host, until the AccountSearch effects test passes.
4. `weft-style` and `weft-layout`, checked with layout-tree snapshots.
5. `weft-render` and `weft-client`, putting the Counter on screen.
6. `weft-server`, with snapshots, resumption and server functions.
7. Workers, persistence, embeds and the conformance suite.

Every step ends with a test suite that passes before the next begins, which keeps the build test-first from the parser up.

## The Counter example and design decisions

Sean’s Counter is valid Weft as written once it sits inside a `<weft version="1">` root. The questions it raises are answered below, followed by the three design calls Sean settled on Dec 25, 2026.

### Questions the example raises

| In the example | Question | How Weft resolves it |
| --- | --- | --- |
| `count += 1` | Is this mutation? | No. It writes to a draft that is committed atomically, and compiles to returning `{ ...state, count: state.count + 1 }` |
| `count: number = initial` | Does `count` follow `initial` if the parent changes it? | No. State initializes once at mount. Use `@props` to react on purpose, or `derived` for values that should always follow props |
| `number` | Integer or float? | `number` is an alias for `float`. `weft check` suggests `int` for counters, which traps on overflow instead of losing precision |
| `on:click="decrement"` | A string or code? | A message expression, checked against the component’s message union at compile time |
| `<heading>` | Which level? | The depth of its enclosing sections |
| `display: stack` | Which direction? | The block axis by default; `axis: inline` for a row |
| Props on separate lines | What separates declarations? | `props`, `state` and `derived` are field lists separated by newlines or commas |
| `<output>` | What does it mean? | A polite live region, so screen readers announce the new count; `announce="off"` silences it |
| Nothing reports the count | How does a parent find out? | Declare `<events> changed(count: int) </events>` and `emit` it |
| Two buttons, no handlers in code | Where would network or timers go? | In commands returned with `do`, never inside the action |

### The Counter in Weft 1

```
<weft version="1">
  <component name="Counter">
    <props>
      initial: int = 0
      label: string = "Count"
    </props>
    <state>
      count: int = initial
    </state>
    <events>
      changed(count: int)
    </events>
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
      increment => { count += 1; emit changed(count) }
      decrement => { count -= 1; emit changed(count) }
    </actions>
  </component>
</weft>
```

The only changes from Sean’s original are `int` in place of `number` and the optional `changed` event.

### Decided design calls

1. **State lives in each component, with shared stores.** Each component instance keeps its own state, and stores hold state that several components share. This composes well and suits embeds and large pages. Replay and snapshots still work, because every instance’s state is plain data.
2. **Weft Script is the language.** It has TypeScript-shaped syntax, sound types and no ambient effects, so actions stay pure and the Rust engine needs no JavaScript engine. TypeScript stays usable for heavy code through Wasm components.
3. **Version 1 has no margins and no specificity.** Parents set spacing with `gap` and `padding`, and the later rule wins inside a cascade layer. Either can be added in a later version if real use calls for it.

### Smaller open items

- Whether stores are one per document by default (as written) or one per subtree.
- Whether `@prefers (scheme)` picks light or dark automatically when a theme defines both, or only when the theme opts in.
- How far Tier 0 documents go beyond forms: no runtime at all (as written), or a tiny declarative set such as disclosures and tabs.
