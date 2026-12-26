//! The five-layer cascade and computed styles.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::OnceLock;

use crate::props::{self, GridLine};
use crate::selector::Matcher;
use crate::sheet::{Cmp, Cond, Decl, Rule, Sheet, Target, Theme};
use crate::tree::{NodeId, ScopeId, Tree};
use crate::value::{Color, Groups, Op, Unit, Val};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Display {
    Flow,
    Stack,
    Grid,
    Layer,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Block,
    Inline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
    Baseline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Distribute {
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Start,
    Center,
    End,
    Justify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextWrap {
    Wrap,
    NoWrap,
    Balance,
    Pretty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overflow {
    Visible,
    Clip,
    Scroll,
    Auto,
}

/// A size: `auto`, a length, a percentage of the container, or a keyword.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Size {
    Auto,
    Length(f32),
    Percent(f32),
    /// A length plus a percentage, from arithmetic like `100% - 2rem`.
    Calc(f32, f32),
    Fit,
    Fill,
    MinContent,
    MaxContent,
}

impl Size {
    /// The size in pixels against a container size, if it is a length or percentage.
    pub fn resolve(self, container: Option<f32>) -> Option<f32> {
        match self {
            Size::Length(px) => Some(px),
            Size::Percent(p) => container.map(|c| c * p / 100.0),
            Size::Calc(px, p) => container.map(|c| px + c * p / 100.0),
            _ => None,
        }
    }
}

/// A grid track size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Track {
    Length(f32),
    Percent(f32),
    Fr(f32),
    Auto,
    MinContent,
    MaxContent,
}

/// A length in pixels, or as written for a renderer that resolves it later.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Length {
    Px(f32),
}

/// The four sides of a box, in logical order.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Edges {
    pub block_start: f32,
    pub inline_end: f32,
    pub block_end: f32,
    pub inline_start: f32,
}

impl Edges {
    pub fn inline(&self) -> f32 {
        self.inline_start + self.inline_end
    }

    pub fn block(&self) -> f32 {
        self.block_start + self.block_end
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gap {
    pub block: f32,
    pub inline: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub block: Align,
    pub inline: Align,
}

/// How a line height was specified; a factor inherits as a factor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LineHeight {
    Factor(f32),
    Px(f32),
}

/// An element's computed style. Lengths are in pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Computed {
    pub display: Display,
    pub axis: Axis,
    pub gap: Gap,
    /// `None` means the default, `stretch`.
    pub align: Option<Align>,
    pub distribute: Distribute,
    pub wrap: bool,
    pub grow: f32,
    pub shrink: f32,
    pub basis: Size,
    pub columns: Vec<Track>,
    pub rows: Vec<Track>,
    pub areas: Vec<Vec<String>>,
    pub area: Option<String>,
    pub column: GridLine,
    pub row: GridLine,
    pub place: Place,
    pub inline_size: Size,
    pub block_size: Size,
    pub min_inline_size: Size,
    pub min_block_size: Size,
    /// `Auto` means no maximum.
    pub max_inline_size: Size,
    pub max_block_size: Size,
    pub padding: Edges,
    pub border: Edges,
    pub border_color: Color,
    pub radius: f32,
    pub overflow: Overflow,
    pub sticky: bool,
    pub font_size: f32,
    pub font_weight: u16,
    pub font_family: Vec<String>,
    pub italic: bool,
    pub line_height: f32,
    pub line_height_spec: LineHeight,
    pub letter_spacing: f32,
    pub color: Color,
    pub accent: Option<Color>,
    pub text_align: TextAlign,
    pub text_wrap: TextWrap,
    pub background: Option<Color>,
    pub opacity: f32,
    pub visible: bool,
    /// Tokens in scope, inherited, by name without the `$`.
    pub tokens: Rc<BTreeMap<String, Groups>>,
}

/// The reader's settings: the user layer, and the answers to `@prefers`.
#[derive(Debug, Clone, Default)]
pub struct Prefs {
    /// No text renders smaller than this.
    pub min_font_size: Option<f32>,
    /// No line height is less than this factor of the font size.
    pub line_spacing: Option<f32>,
    pub reduced_motion: bool,
    pub more_contrast: bool,
    pub dark: bool,
    pub reduced_transparency: bool,
    pub forced_colors: bool,
    pub print: bool,
}

/// The reference size of `rem`.
pub const ROOT_FONT_SIZE: f32 = 16.0;

const ENGINE: u8 = 0;
const THEME: u8 = 1;
const COMPONENT: u8 = 2;
const INSTANCE: u8 = 3;

/// The engine's built-in look for elements: cascade layer 1.
pub const ENGINE_DEFAULTS: &str = r#"
heading, p, quote, code, codeblock, math, em, strong, mark, sub, sup, kbd, abbr, time, link,
item, term, def, caption, cell, output, label, button {
  display: flow;
}
heading { font-size: 2rem; font-weight: 700; }
:is(section, article, aside, nav) :is(section, article, aside, nav) heading { font-size: 1.5rem; }
:is(section, article, aside, nav) :is(section, article, aside, nav) :is(section, article, aside, nav) heading { font-size: 1.25rem; }
:is(section, article, aside, nav) :is(section, article, aside, nav) :is(section, article, aside, nav) :is(section, article, aside, nav) heading { font-size: 1.125rem; }
strong { font-weight: 700; }
em { font-style: italic; }
code, kbd, codeblock { font-family: monospace; }
button { padding: 0.25rem 0.75rem; border: 1px solid currentcolor; inline-size: fit; }
"#;

pub(crate) fn engine_sheet() -> &'static Sheet {
    static SHEET: OnceLock<Sheet> = OnceLock::new();
    SHEET.get_or_init(|| {
        let src = format!(
            "<weft version=\"1\"><component name=\"Engine\"><style>{ENGINE_DEFAULTS}</style></component></weft>"
        );
        let m = crate::module_styles(&src).expect("the engine defaults are valid");
        m.components.into_iter().next().expect("one sheet").1
    })
}

/// Builds the cascade for a tree: the engine defaults, themes, component sheets by
/// scope, and the reader's settings.
pub struct Cascade<'t> {
    tree: &'t Tree,
    sheets: Vec<(Option<ScopeId>, &'t Sheet)>,
    themes: Vec<&'t Theme>,
    prefs: Prefs,
}

impl<'t> Cascade<'t> {
    pub fn new(tree: &'t Tree) -> Self {
        Cascade {
            tree,
            sheets: vec![(None, engine_sheet())],
            themes: Vec::new(),
            prefs: Prefs::default(),
        }
    }

    /// Adds a component's (or the document's) style block for the scope it styles.
    pub fn sheet(&mut self, scope: ScopeId, sheet: &'t Sheet) -> &mut Self {
        self.sheets.push((Some(scope), sheet));
        self
    }

    pub fn theme(&mut self, theme: &'t Theme) -> &mut Self {
        self.themes.push(theme);
        self
    }

    pub fn prefs(&mut self, prefs: Prefs) -> &mut Self {
        self.prefs = prefs;
        self
    }

    /// Matches every rule against every element.
    pub fn finish(self) -> Styles<'t> {
        let mut matched = vec![Vec::new(); self.tree.len()];
        for node in self.tree.elements() {
            let el = self.tree.element_data(node).expect("an element");
            for (si, (scope, sheet)) in self.sheets.iter().enumerate() {
                let m = Matcher {
                    tree: self.tree,
                    scope: *scope,
                };
                for (ri, rule) in sheet.rules.iter().enumerate() {
                    let hit = rule.selectors.iter().find_map(|s| m.matches(s, node));
                    let Some(hit) = hit else { continue };
                    let layer = match scope {
                        None => ENGINE,
                        Some(s) if hit.via_part || (el.hosts.is_some() && el.scope == *s) => {
                            INSTANCE
                        }
                        Some(_) => COMPONENT,
                    };
                    matched[node].push(Match {
                        layer,
                        order: (si, ri),
                        rule,
                    });
                }
            }
            matched[node].sort_by_key(|m| (m.layer, m.order));
        }
        let mut tokens = BTreeMap::new();
        for theme in &self.themes {
            for (name, value) in &theme.tokens {
                let v = subst(value, &tokens);
                tokens.insert(name.clone(), v);
            }
        }
        let _ = THEME;
        Styles {
            tree: self.tree,
            matched,
            root_tokens: Rc::new(tokens),
            prefs: self.prefs,
        }
    }
}

#[derive(Clone)]
struct Match<'t> {
    layer: u8,
    order: (usize, usize),
    rule: &'t Rule,
}

/// The matched rules for every element, ready to compute styles under a constraint.
pub struct Styles<'t> {
    tree: &'t Tree,
    matched: Vec<Vec<Match<'t>>>,
    root_tokens: Rc<BTreeMap<String, Groups>>,
    prefs: Prefs,
}

/// What lengths resolve against.
struct Cx<'a> {
    font_size: f32,
    line_height: f32,
    /// The inline constraint, for percentages and `cqi`.
    avail: Option<f32>,
    tokens: &'a BTreeMap<String, Groups>,
}

/// A length as pixels plus a percentage.
#[derive(Debug, Clone, Copy, Default)]
struct Lin {
    px: f32,
    pct: f32,
}

impl<'t> Styles<'t> {
    pub fn tree(&self) -> &'t Tree {
        self.tree
    }

    pub fn prefs(&self) -> &Prefs {
        &self.prefs
    }

    /// Computes a node's style, with every ancestor given the same constraint.
    pub fn resolve(&self, node: NodeId, avail: Option<f32>) -> Computed {
        let mut chain = vec![node];
        while let Some(p) = self.tree.parent(*chain.last().expect("a node")) {
            chain.push(p);
        }
        let mut parent: Option<Computed> = None;
        for &n in chain.iter().rev() {
            parent = Some(self.compute(n, parent.as_ref(), avail));
        }
        parent.expect("a style")
    }

    /// Computes one node's style from its parent's, under the inline constraint its
    /// parent passes down. A text node gets its parent's inherited values.
    pub fn compute(&self, node: NodeId, parent: Option<&Computed>, avail: Option<f32>) -> Computed {
        let mut c = self.inherit(parent);
        if self.tree.element_data(node).is_none() {
            return c;
        }
        // The winning declaration for each property, in cascade order.
        let mut winners: BTreeMap<&'static str, &Decl> = BTreeMap::new();
        let mut token_decls = Vec::new();
        for m in &self.matched[node] {
            if !m.rule.conds.iter().all(|cond| self.holds(cond, avail)) {
                continue;
            }
            for d in &m.rule.decls {
                match &d.target {
                    Target::Prop(def) => {
                        winners.insert(def.name, d);
                    }
                    Target::Token(name) => token_decls.push((name.clone(), d)),
                }
            }
        }
        if !token_decls.is_empty() {
            let mut map = (*c.tokens).clone();
            for (name, d) in token_decls {
                let v = subst(&d.value, &map);
                map.insert(name, v);
            }
            c.tokens = Rc::new(map);
        }
        let tokens = c.tokens.clone();
        let value = |name: &str| winners.get(name).map(|d| subst(&d.value, &tokens));

        // Font size first: `em` in it means the parent's size.
        let parent_size = parent.map_or(ROOT_FONT_SIZE, |p| p.font_size);
        if let Some(v) = value("font-size") {
            let cx = Cx {
                font_size: parent_size,
                line_height: parent.map_or(ROOT_FONT_SIZE * 1.4, |p| p.line_height),
                avail: Some(parent_size * 100.0),
                tokens: &tokens,
            };
            // A percentage of the parent's font size.
            let l = lin(&v[0][0], &cx);
            c.font_size = l.px + parent_size * l.pct / 100.0;
        }
        if let Some(min) = self.prefs.min_font_size {
            c.font_size = c.font_size.max(min);
        }
        if let Some(v) = value("line-height") {
            c.line_height_spec = match &v[0][0] {
                Val::Ident(_) => LineHeight::Factor(1.4),
                Val::Num(n, Unit::None) => LineHeight::Factor(*n as f32),
                other => {
                    let cx = self.cx(&c, avail, &tokens);
                    LineHeight::Px(lin(other, &cx).px)
                }
            };
        }
        c.line_height = match c.line_height_spec {
            LineHeight::Factor(f) => f * c.font_size,
            LineHeight::Px(px) => px,
        };
        if let Some(f) = self.prefs.line_spacing {
            c.line_height = c.line_height.max(f * c.font_size);
        }
        let cx = self.cx(&c, avail, &tokens);
        let px = |v: &Val| {
            let l = lin(v, &cx);
            l.px + avail.unwrap_or(0.0) * l.pct / 100.0
        };
        let word = |v: &Groups| match &v[0][0] {
            Val::Ident(w) => w.clone(),
            _ => String::new(),
        };
        let size = |v: &Groups| match &v[0][0] {
            Val::Ident(w) => match w.as_str() {
                "fit" => Size::Fit,
                "fill" => Size::Fill,
                "min-content" => Size::MinContent,
                "max-content" => Size::MaxContent,
                _ => Size::Auto,
            },
            other => {
                let l = lin(other, &cx);
                if l.pct == 0.0 {
                    Size::Length(l.px)
                } else if l.px == 0.0 {
                    Size::Percent(l.pct)
                } else {
                    Size::Calc(l.px, l.pct)
                }
            }
        };
        let align = |w: &str| match w {
            "start" | "block-start" | "inline-start" => Align::Start,
            "center" => Align::Center,
            "end" | "block-end" | "inline-end" => Align::End,
            "baseline" => Align::Baseline,
            _ => Align::Stretch,
        };
        let spacing = |v: &Groups| -> Edges {
            let p: Vec<f32> = v[0].iter().map(px).collect();
            match p[..] {
                [a] => Edges {
                    block_start: a,
                    inline_end: a,
                    block_end: a,
                    inline_start: a,
                },
                [b, i] => Edges {
                    block_start: b,
                    inline_end: i,
                    block_end: b,
                    inline_start: i,
                },
                [bs, i, be] => Edges {
                    block_start: bs,
                    inline_end: i,
                    block_end: be,
                    inline_start: i,
                },
                [bs, ie, be, is] => Edges {
                    block_start: bs,
                    inline_end: ie,
                    block_end: be,
                    inline_start: is,
                },
                _ => Edges::default(),
            }
        };
        let pair = |v: &Groups| -> (f32, f32) {
            let p: Vec<f32> = v[0].iter().map(px).collect();
            (p[0], *p.get(1).unwrap_or(&p[0]))
        };
        let tracks = |v: &Groups| -> Vec<Track> {
            fn push(out: &mut Vec<Track>, t: &Val, px: &dyn Fn(&Val) -> f32, cx: &Cx) {
                match t {
                    Val::Ident(w) => out.push(match w.as_str() {
                        "min-content" => Track::MinContent,
                        "max-content" => Track::MaxContent,
                        _ => Track::Auto,
                    }),
                    Val::Num(n, Unit::Fr) => out.push(Track::Fr(*n as f32)),
                    Val::Func(f, args) if f == "repeat" => {
                        let n = match args[0][..] {
                            [Val::Num(n, _)] => n as usize,
                            _ => 1,
                        };
                        for _ in 0..n {
                            for inner in &args[1] {
                                push(out, inner, px, cx);
                            }
                        }
                    }
                    other => {
                        let l = lin(other, cx);
                        out.push(if l.pct != 0.0 && l.px == 0.0 {
                            Track::Percent(l.pct)
                        } else {
                            Track::Length(px(other))
                        });
                    }
                }
            }
            let mut out = Vec::new();
            for t in &v[0] {
                push(&mut out, t, &px, &cx);
            }
            out
        };

        for &name in winners.keys() {
            let v = value(name).expect("a winner");
            match name {
                "display" => {
                    c.display = match word(&v).as_str() {
                        "flow" => Display::Flow,
                        "grid" => Display::Grid,
                        "layer" => Display::Layer,
                        "none" => Display::None,
                        _ => Display::Stack,
                    }
                }
                "axis" => {
                    c.axis = if word(&v) == "inline" {
                        Axis::Inline
                    } else {
                        Axis::Block
                    }
                }
                "gap" => {
                    let (b, i) = pair(&v);
                    c.gap = Gap {
                        block: b,
                        inline: i,
                    };
                }
                "align" => c.align = Some(align(&word(&v))),
                "distribute" => {
                    c.distribute = match word(&v).as_str() {
                        "center" => Distribute::Center,
                        "end" => Distribute::End,
                        "space-between" => Distribute::SpaceBetween,
                        "space-around" => Distribute::SpaceAround,
                        "space-evenly" => Distribute::SpaceEvenly,
                        _ => Distribute::Start,
                    }
                }
                "wrap" => c.wrap = word(&v) == "wrap",
                "grow" => c.grow = number(&v[0][0], &cx),
                "shrink" => c.shrink = number(&v[0][0], &cx),
                "basis" => c.basis = size(&v),
                "columns" => c.columns = tracks(&v),
                "rows" => c.rows = tracks(&v),
                "areas" => {
                    c.areas = v[0]
                        .iter()
                        .filter_map(|r| match r {
                            Val::Str(s) => Some(s.split_whitespace().map(str::to_string).collect()),
                            _ => None,
                        })
                        .collect()
                }
                "area" => c.area = Some(word(&v)),
                "column" => c.column = props::grid_line(&v).unwrap_or_default(),
                "row" => c.row = props::grid_line(&v).unwrap_or_default(),
                "place" => {
                    let words: Vec<String> = v[0]
                        .iter()
                        .map(|w| match w {
                            Val::Ident(s) => s.clone(),
                            _ => String::new(),
                        })
                        .collect();
                    let b = align(&words[0]);
                    let i = words.get(1).map_or(b, |w| align(w));
                    c.place = Place {
                        block: b,
                        inline: i,
                    };
                }
                "inline-size" => c.inline_size = size(&v),
                "block-size" => c.block_size = size(&v),
                "min-inline-size" => c.min_inline_size = size(&v),
                "min-block-size" => c.min_block_size = size(&v),
                "max-inline-size" => c.max_inline_size = size(&v),
                "max-block-size" => c.max_block_size = size(&v),
                "padding" => c.padding = spacing(&v),
                "padding-block" => {
                    let (s, e) = pair(&v);
                    c.padding.block_start = s;
                    c.padding.block_end = e;
                }
                "padding-inline" => {
                    let (s, e) = pair(&v);
                    c.padding.inline_start = s;
                    c.padding.inline_end = e;
                }
                "padding-block-start" => c.padding.block_start = px(&v[0][0]),
                "padding-block-end" => c.padding.block_end = px(&v[0][0]),
                "padding-inline-start" => c.padding.inline_start = px(&v[0][0]),
                "padding-inline-end" => c.padding.inline_end = px(&v[0][0]),
                "border" | "border-width" => {
                    if name == "border-width" {
                        c.border = spacing(&v);
                    } else {
                        let mut width = 0.0;
                        let mut none = false;
                        for t in &v[0] {
                            match t {
                                Val::Ident(w) if w == "none" => none = true,
                                Val::Ident(w) if w == "currentcolor" || w == "transparent" => {
                                    c.border_color = color(t, &cx, &self.prefs, &c.color);
                                }
                                Val::Ident(_) => {}
                                _ if props::shape(t, None) == Ok(Some(crate::Shape::Color)) => {
                                    c.border_color = color(t, &cx, &self.prefs, &c.color);
                                }
                                _ => width = px(t),
                            }
                        }
                        let w = if none { 0.0 } else { width };
                        c.border = Edges {
                            block_start: w,
                            inline_end: w,
                            block_end: w,
                            inline_start: w,
                        };
                    }
                }
                "border-color" => c.border_color = color(&v[0][0], &cx, &self.prefs, &c.color),
                "border-radius" => c.radius = px(&v[0][0]),
                "overflow" => {
                    c.overflow = match word(&v).as_str() {
                        "clip" => Overflow::Clip,
                        "scroll" => Overflow::Scroll,
                        "auto" => Overflow::Auto,
                        _ => Overflow::Visible,
                    }
                }
                "position" => c.sticky = word(&v) == "sticky",
                "font-weight" => {
                    c.font_weight = match &v[0][0] {
                        Val::Ident(w) if w == "bold" => 700,
                        Val::Ident(_) => 400,
                        other => number(other, &cx) as u16,
                    }
                }
                "font-family" => {
                    c.font_family = v
                        .iter()
                        .filter_map(|g| match g.first() {
                            Some(Val::Str(s) | Val::Ident(s)) => Some(s.clone()),
                            Some(Val::Func(f, args)) if f == "font" => {
                                match args.first().and_then(|a| a.first()) {
                                    Some(Val::Str(s)) => Some(s.clone()),
                                    _ => None,
                                }
                            }
                            _ => None,
                        })
                        .collect()
                }
                "font-style" => c.italic = word(&v) == "italic",
                "letter-spacing" => c.letter_spacing = px(&v[0][0]),
                "color" => {
                    let inherited = parent.map_or(Color::BLACK, |p| p.color.clone());
                    c.color = color(&v[0][0], &cx, &self.prefs, &inherited);
                }
                "accent" => c.accent = Some(color(&v[0][0], &cx, &self.prefs, &c.color)),
                "background" => c.background = Some(color(&v[0][0], &cx, &self.prefs, &c.color)),
                "text-align" => {
                    c.text_align = match word(&v).as_str() {
                        "center" => TextAlign::Center,
                        "end" => TextAlign::End,
                        "justify" => TextAlign::Justify,
                        _ => TextAlign::Start,
                    }
                }
                "text-wrap" => {
                    c.text_wrap = match word(&v).as_str() {
                        "nowrap" => TextWrap::NoWrap,
                        "balance" => TextWrap::Balance,
                        "pretty" => TextWrap::Pretty,
                        _ => TextWrap::Wrap,
                    }
                }
                "opacity" => c.opacity = number(&v[0][0], &cx),
                "visibility" => c.visible = word(&v) != "hidden",
                _ => {}
            }
        }
        // `flow` separates block children by one line unless told otherwise.
        if !winners.contains_key("gap") && c.display == Display::Flow {
            c.gap = Gap {
                block: c.line_height,
                inline: c.line_height,
            };
        }
        c
    }

    fn cx<'a>(
        &self,
        c: &Computed,
        avail: Option<f32>,
        tokens: &'a BTreeMap<String, Groups>,
    ) -> Cx<'a> {
        Cx {
            font_size: c.font_size,
            line_height: c.line_height,
            avail,
            tokens,
        }
    }

    /// Inherited properties from the parent; everything else at its initial value.
    fn inherit(&self, parent: Option<&Computed>) -> Computed {
        let initial = Computed {
            display: Display::Stack,
            axis: Axis::Block,
            gap: Gap {
                block: 0.0,
                inline: 0.0,
            },
            align: None,
            distribute: Distribute::Start,
            wrap: false,
            grow: 0.0,
            shrink: 1.0,
            basis: Size::Auto,
            columns: Vec::new(),
            rows: Vec::new(),
            areas: Vec::new(),
            area: None,
            column: GridLine::default(),
            row: GridLine::default(),
            place: Place {
                block: Align::Stretch,
                inline: Align::Stretch,
            },
            inline_size: Size::Auto,
            block_size: Size::Auto,
            min_inline_size: Size::Auto,
            min_block_size: Size::Auto,
            max_inline_size: Size::Auto,
            max_block_size: Size::Auto,
            padding: Edges::default(),
            border: Edges::default(),
            border_color: Color::Current,
            radius: 0.0,
            overflow: Overflow::Visible,
            sticky: false,
            font_size: ROOT_FONT_SIZE,
            font_weight: 400,
            font_family: vec!["system-ui".to_string()],
            italic: false,
            line_height: ROOT_FONT_SIZE * 1.4,
            line_height_spec: LineHeight::Factor(1.4),
            letter_spacing: 0.0,
            color: Color::BLACK,
            accent: None,
            text_align: TextAlign::Start,
            text_wrap: TextWrap::Wrap,
            background: None,
            opacity: 1.0,
            visible: true,
            tokens: self.root_tokens.clone(),
        };
        match parent {
            None => initial,
            Some(p) => Computed {
                font_size: p.font_size,
                font_weight: p.font_weight,
                font_family: p.font_family.clone(),
                italic: p.italic,
                line_height: p.line_height,
                line_height_spec: p.line_height_spec,
                letter_spacing: p.letter_spacing,
                color: p.color.clone(),
                accent: p.accent.clone(),
                text_align: p.text_align,
                text_wrap: p.text_wrap,
                visible: p.visible,
                tokens: p.tokens.clone(),
                ..initial
            },
        }
    }

    fn holds(&self, cond: &Cond, avail: Option<f32>) -> bool {
        match cond {
            Cond::Container(tests) => tests.iter().all(|(inline, cmp, v)| {
                let Some(size) = (if *inline { avail } else { None }) else {
                    return false;
                };
                let empty = BTreeMap::new();
                let cx = Cx {
                    font_size: ROOT_FONT_SIZE,
                    line_height: ROOT_FONT_SIZE * 1.4,
                    avail: Some(size),
                    tokens: &empty,
                };
                let limit = lin(v, &cx).px;
                match cmp {
                    Cmp::Lt => size < limit,
                    Cmp::Gt => size > limit,
                    Cmp::Lte => size <= limit,
                    Cmp::Gte => size >= limit,
                }
            }),
            Cond::Prefers(f, v) => {
                let p = &self.prefs;
                match (f.as_str(), v.as_str()) {
                    ("motion", "reduce") => p.reduced_motion,
                    ("motion", _) => !p.reduced_motion,
                    ("contrast", "more") => p.more_contrast,
                    ("contrast", "less") => false,
                    ("contrast", _) => !p.more_contrast,
                    ("scheme", "dark") => p.dark,
                    ("scheme", _) => !p.dark,
                    ("transparency", "reduce") => p.reduced_transparency,
                    ("transparency", _) => !p.reduced_transparency,
                    _ => false,
                }
            }
            Cond::Output(o) => (o == "print") == self.prefs.print,
        }
    }
}

/// Replaces token references with their values.
fn subst(groups: &Groups, tokens: &BTreeMap<String, Groups>) -> Groups {
    fn term(v: &Val, tokens: &BTreeMap<String, Groups>) -> Val {
        match v {
            Val::Token(name) => match tokens.get(name) {
                Some(g) if g.len() == 1 && g[0].len() == 1 => g[0][0].clone(),
                _ => v.clone(),
            },
            Val::Bin(a, op, b) => {
                Val::Bin(Box::new(term(a, tokens)), *op, Box::new(term(b, tokens)))
            }
            Val::Neg(x) => Val::Neg(Box::new(term(x, tokens))),
            Val::Func(f, args) => Val::Func(f.clone(), subst(args, tokens)),
            Val::Named(n, inner) => {
                Val::Named(n.clone(), inner.iter().map(|t| term(t, tokens)).collect())
            }
            _ => v.clone(),
        }
    }
    let mut out: Groups = Vec::new();
    for g in groups {
        // A token that holds a whole comma list (like a font stack) splices in.
        if let [Val::Token(name)] = &g[..]
            && let Some(value) = tokens.get(name)
            && (value.len() > 1 || value[0].len() > 1)
        {
            out.extend(value.iter().cloned());
            continue;
        }
        out.push(g.iter().map(|t| term(t, tokens)).collect());
    }
    out
}

fn lin(v: &Val, cx: &Cx) -> Lin {
    match v {
        Val::Num(n, u) => {
            let n = *n as f32;
            let px = |p: f32| Lin { px: p, pct: 0.0 };
            match u {
                Unit::None | Unit::Px => px(n),
                Unit::Rem => px(n * ROOT_FONT_SIZE),
                Unit::Em => px(n * cx.font_size),
                Unit::Ch => px(n * cx.font_size * 0.5),
                Unit::Lh => px(n * cx.line_height),
                Unit::Percent => Lin { px: 0.0, pct: n },
                Unit::Cqi => px(n * cx.avail.unwrap_or(0.0) / 100.0),
                Unit::Cqb => px(0.0),
                Unit::Fr | Unit::Ms | Unit::S | Unit::Deg => px(n),
            }
        }
        Val::Neg(x) => {
            let l = lin(x, cx);
            Lin {
                px: -l.px,
                pct: -l.pct,
            }
        }
        Val::Bin(a, op, b) => {
            let (l, r) = (lin(a, cx), lin(b, cx));
            let scalar = |v: &Val| matches!(v, Val::Num(_, Unit::None));
            match op {
                Op::Add => Lin {
                    px: l.px + r.px,
                    pct: l.pct + r.pct,
                },
                Op::Sub => Lin {
                    px: l.px - r.px,
                    pct: l.pct - r.pct,
                },
                Op::Mul if scalar(b) => Lin {
                    px: l.px * r.px,
                    pct: l.pct * r.px,
                },
                Op::Mul => Lin {
                    px: l.px * r.px,
                    pct: l.px * r.pct,
                },
                Op::Div => {
                    let d = if r.px == 0.0 { 1.0 } else { r.px };
                    Lin {
                        px: l.px / d,
                        pct: l.pct / d,
                    }
                }
            }
        }
        Val::Token(t) => match cx.tokens.get(t) {
            Some(g) if !g.is_empty() && !g[0].is_empty() => lin(&g[0][0], cx),
            _ => Lin::default(),
        },
        _ => Lin::default(),
    }
}

fn number(v: &Val, cx: &Cx) -> f32 {
    lin(v, cx).px
}

/// Resolves a color value; `currentcolor` is the inherited color.
fn color(v: &Val, cx: &Cx, prefs: &Prefs, current: &Color) -> Color {
    let num = |v: &Val| -> f64 { lin(v, cx).px as f64 };
    let unit = |v: &Val| -> f64 {
        match v {
            Val::Num(n, Unit::Percent) => n / 100.0,
            other => num(other),
        }
    };
    match v {
        Val::Ident(w) if w == "currentcolor" => current.clone(),
        Val::Ident(_) => Color::Transparent,
        Val::Hex(h) => {
            let digits: Vec<f64> = h
                .chars()
                .filter_map(|c| c.to_digit(16).map(f64::from))
                .collect();
            let pair = |i: usize| digits[i] * 16.0 + digits[i + 1];
            match digits.len() {
                3 | 4 => Color::Rgb(
                    digits[0] * 17.0,
                    digits[1] * 17.0,
                    digits[2] * 17.0,
                    digits.get(3).map_or(1.0, |a| a * 17.0 / 255.0),
                ),
                6 | 8 => Color::Rgb(
                    pair(0),
                    pair(2),
                    pair(4),
                    if digits.len() == 8 {
                        pair(6) / 255.0
                    } else {
                        1.0
                    },
                ),
                _ => Color::BLACK,
            }
        }
        Val::Func(f, args) => {
            let flat: Vec<&Val> = args.iter().flatten().collect();
            // `h / a` arrives as a division.
            let split_alpha = |vals: &[&Val]| -> (Vec<Val>, f64) {
                let mut out: Vec<Val> = vals.iter().map(|v| (*v).clone()).collect();
                let mut alpha = 1.0;
                if let Some(Val::Bin(a, Op::Div, b)) = out.last().cloned() {
                    out.pop();
                    out.push(*a);
                    alpha = unit(&b);
                }
                (out, alpha)
            };
            match f.as_str() {
                "oklch" => {
                    let (v, a) = split_alpha(&flat);
                    match &v[..] {
                        [l, c, h] => Color::Oklch(unit(l), num(c), num(h), a),
                        _ => Color::BLACK,
                    }
                }
                "rgb" | "rgba" => {
                    let (v, a) = split_alpha(&flat);
                    match &v[..] {
                        [r, g, b] => Color::Rgb(num(r), num(g), num(b), a),
                        [r, g, b, al] => Color::Rgb(num(r), num(g), num(b), unit(al)),
                        _ => Color::BLACK,
                    }
                }
                "light-dark" => {
                    let pick = |i: usize| {
                        args.get(i)
                            .and_then(|g| g.first())
                            .map_or(Color::BLACK, |v| color(v, cx, prefs, current))
                    };
                    if prefs.dark { pick(1) } else { pick(0) }
                }
                "color-mix" => {
                    let groups: Vec<&Vec<Val>> = args
                        .iter()
                        .filter(|g| !matches!(g.first(), Some(Val::Ident(w)) if w == "in"))
                        .collect();
                    let part = |g: &Vec<Val>| -> (Color, Option<f64>) {
                        let c = g
                            .first()
                            .map_or(Color::BLACK, |v| color(v, cx, prefs, current));
                        let p = g.get(1).map(&unit);
                        (c, p)
                    };
                    match groups[..] {
                        [a, b] => {
                            let (ca, pa) = part(a);
                            let (cb, pb) = part(b);
                            let weight_b = pb.or(pa.map(|p| 1.0 - p)).unwrap_or(0.5);
                            Color::Mix(Box::new(ca), Box::new(cb), weight_b * 100.0)
                        }
                        _ => Color::BLACK,
                    }
                }
                _ => Color::BLACK,
            }
        }
        _ => Color::BLACK,
    }
}
