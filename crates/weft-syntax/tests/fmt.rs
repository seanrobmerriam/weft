//! The canonical style. `weft fmt` has no options; formatting changes only whitespace.

fn fmt(src: &str) -> String {
    weft_syntax::format(src).unwrap_or_else(|e| panic!("{e}\n{src}"))
}

fn module(body: &str) -> String {
    format!("<weft version=\"1\">\n{body}</weft>\n")
}

#[test]
fn markup_is_indented_two_spaces_per_level() {
    let src = "<weft version=\"1\"><document>\n<body>\n        <article>\n<heading>Hi</heading>\n</article></body></document></weft>";
    assert_eq!(
        fmt(src),
        module(
            "  <document>\n    <body>\n      <article>\n        <heading>Hi</heading>\n      </article>\n    </body>\n  </document>\n"
        )
    );
}

#[test]
fn blank_lines_between_siblings_collapse_to_one() {
    let src = module(
        "  <component name=\"A\"></component>\n\n\n\n  <component name=\"B\"></component>\n",
    );
    assert_eq!(
        fmt(&src),
        module("  <component name=\"A\"></component>\n\n  <component name=\"B\"></component>\n")
    );
}

#[test]
fn inline_content_stays_on_one_line_with_collapsed_spaces() {
    let src = module(
        "<document><body><p>\n   Batches   close at <time value={@2026-12-25T17:00Z}>5 PM</time>.\n</p></body></document>\n",
    );
    assert_eq!(
        fmt(&src),
        module(
            "  <document>\n    <body>\n      <p>Batches close at <time value={@2026-12-25T17:00Z}>5 PM</time>.</p>\n    </body>\n  </document>\n"
        )
    );
}

#[test]
fn tags_and_attributes_take_single_spaces() {
    let src = module(
        "<component name=\"C\">\n<template>\n<button   on:click=\"up\"   disabled>+</button>\n<input label=\"Q\"/></template></component>\n",
    );
    assert_eq!(
        fmt(&src),
        module(
            "  <component name=\"C\">\n    <template>\n      <button on:click=\"up\" disabled>+</button>\n      <input label=\"Q\" />\n    </template>\n  </component>\n"
        )
    );
}

#[test]
fn long_open_tags_put_one_attribute_per_line() {
    let src = module(
        "<component name=\"C\"><template><input type=\"search\" label=\"Search every account in the ledger\" value={query} on:input=\"typed(event.value)\" /></template></component>\n",
    );
    assert_eq!(
        fmt(&src),
        module(
            "  <component name=\"C\">\n    <template>\n      <input\n        type=\"search\"\n        label=\"Search every account in the ledger\"\n        value={query}\n        on:input=\"typed(event.value)\"\n      />\n    </template>\n  </component>\n"
        )
    );
}

#[test]
fn interpolations_are_tight_and_records_inside_them_are_spaced() {
    let src = module(
        "<component name=\"C\">\n<template>\n<output>{ count }</output>\n<Map props={{from:a,to:b}} /></template></component>\n",
    );
    assert_eq!(
        fmt(&src),
        module(
            "  <component name=\"C\">\n    <template>\n      <output>{count}</output>\n      <Map props={{ from: a, to: b }} />\n    </template>\n  </component>\n"
        )
    );
}

#[test]
fn one_line_raw_blocks_stay_on_one_line() {
    let src = module(
        "<component name=\"S\">\n<props>value:int,step:int=1</props><state></state></component>\n",
    );
    assert_eq!(
        fmt(&src),
        module(
            "  <component name=\"S\">\n    <props> value: int, step: int = 1 </props>\n    <state></state>\n  </component>\n"
        )
    );
}

#[test]
fn script_spacing_is_normalized() {
    let src = module(
        "<actions>\nsettled(q:string)=>{\nresults=Loading\ndo http.get< Hit[] >( `/api?q=${q}` )->found as lookup\nitems ++= [ -x , y..z ]\nlet r = xs.map( l=>{...l,qty:l.qty*2} )\n}\n</actions>\n",
    );
    assert_eq!(
        fmt(&src),
        module(
            "  <actions>\n    settled(q: string) => {\n      results = Loading\n      do http.get<Hit[]>(`/api?q=${q}`) -> found as lookup\n      items ++= [-x, y..z]\n      let r = xs.map(l => { ...l, qty: l.qty * 2 })\n    }\n  </actions>\n"
        )
    );
}

#[test]
fn script_keeps_line_breaks_and_indents_by_brackets() {
    let src = module(
        "<script>\nfn label(s: Status): string => match s {\n      Idle      => \"Ready\",\n    Failed(m) => `Could not load: ${m}`,\n}\n\n\nfn subtotal(lines: Line[]): decimal =>\nlines.sum(l => l.price * l.qty)\n</script>\n",
    );
    assert_eq!(
        fmt(&src),
        module(
            "  <script>\n    fn label(s: Status): string => match s {\n      Idle => \"Ready\",\n      Failed(m) => `Could not load: ${m}`,\n    }\n\n    fn subtotal(lines: Line[]): decimal =>\n      lines.sum(l => l.price * l.qty)\n  </script>\n"
        )
    );
}

#[test]
fn comments_are_kept() {
    let src = module(
        "<server>\n// posts in one transaction\nfn rates(): Task<Rate[]> = native(\"fx::current_rates\") /* rust */\n</server>\n",
    );
    assert_eq!(
        fmt(&src),
        module(
            "  <server>\n    // posts in one transaction\n    fn rates(): Task<Rate[]> = native(\"fx::current_rates\") /* rust */\n  </server>\n"
        )
    );
}

#[test]
fn style_spacing_is_normalized_but_selector_spaces_keep_their_meaning() {
    let src = module(
        "<style>\nsection{display:stack;gap:1rem}\nnav a>b,.x :hover{color:oklch( 22% 0.02 260 )}\nli:nth(2n+1){padding:$space.2*2}\n</style>\n",
    );
    assert_eq!(
        fmt(&src),
        module(
            "  <style>\n    section { display: stack; gap: 1rem }\n    nav a > b, .x :hover { color: oklch(22% 0.02 260) }\n    li:nth(2n+1) { padding: $space.2*2 }\n  </style>\n"
        )
    );
}

#[test]
fn style_blocks_keep_line_breaks() {
    let src = module(
        "<style>\n@container (inline-size > 40rem) {\nsection { columns: 16rem 1fr; areas: \"nav main\"; }\n}\n</style>\n",
    );
    assert_eq!(
        fmt(&src),
        module(
            "  <style>\n    @container (inline-size > 40rem) {\n      section { columns: 16rem 1fr; areas: \"nav main\"; }\n    }\n  </style>\n"
        )
    );
}

#[test]
fn theme_alignment_becomes_single_spaces() {
    let src = module(
        "<theme name=\"t\">\n  color.ink:    oklch(22% 0.02 260)\n  space.2:      0.5rem\n</theme>\n",
    );
    assert_eq!(
        fmt(&src),
        module(
            "  <theme name=\"t\">\n    color.ink: oklch(22% 0.02 260)\n    space.2: 0.5rem\n  </theme>\n"
        )
    );
}

#[test]
fn markup_comments_get_their_own_line() {
    let src = module("<!-- note --><document></document>\n");
    assert_eq!(
        fmt(&src),
        module("  <!-- note -->\n  <document></document>\n")
    );
}

#[test]
fn children_written_on_one_line_stay_on_one_line_when_they_fit() {
    let src = module(
        "<component name=\"C\">\n<template>\n<case Loaded(rows)>  <Table rows={rows} /></case>\n</template>\n</component>\n",
    );
    assert_eq!(
        fmt(&src),
        module(
            "  <component name=\"C\">\n    <template>\n      <case Loaded(rows)><Table rows={rows} /></case>\n    </template>\n  </component>\n"
        )
    );
}

#[test]
fn elif_and_else_sit_level_with_their_if() {
    let src = module(
        "<component name=\"C\">\n<template>\n<if test={a}>\n<p>A</p>\n<elif test={b} />\n<p>B</p>\n<else />\n<p>C</p>\n</if>\n</template>\n</component>\n",
    );
    assert_eq!(
        fmt(&src),
        module(
            "  <component name=\"C\">\n    <template>\n      <if test={a}>\n        <p>A</p>\n      <elif test={b} />\n        <p>B</p>\n      <else />\n        <p>C</p>\n      </if>\n    </template>\n  </component>\n"
        )
    );
}
