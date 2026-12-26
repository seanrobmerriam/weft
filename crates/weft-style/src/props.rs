//! The property table: every property and its type. Inheritance (typography, color
//! and tokens only) is applied in the cascade.

use std::collections::HashMap;

use crate::value::{Op, Shape, Unit, Val};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Keywords(&'static [&'static str]),
    /// A length or percentage, with arithmetic and tokens.
    Length,
    /// A length, percentage, `auto`, `fit`, `fill`, `min-content` or `max-content`.
    Size,
    /// One to four lengths: block-start, inline-end, block-end, inline-start.
    Spacing,
    /// One or two lengths: block, then inline.
    Pair,
    Number,
    LineHeight,
    FontWeight,
    FontFamily,
    Color,
    /// Width, line style and color, in any order, or `none`.
    Border,
    Tracks,
    Areas,
    /// One name.
    Name,
    /// A comma list of names.
    Names,
    GridLine,
    /// One or two alignments: block, then inline.
    Place,
    Transition,
}

#[derive(Debug)]
pub(crate) struct PropDef {
    pub name: &'static str,
    pub kind: Kind,
}

const ALIGN: &[&str] = &["start", "center", "end", "stretch", "baseline"];

macro_rules! props {
    ($($name:literal => $kind:expr;)*) => {
        &[$(PropDef { name: $name, kind: $kind }),*]
    };
}

use Kind::*;

pub(crate) const PROPS: &[PropDef] = props! {
    "display" => Keywords(&["flow", "stack", "grid", "layer", "none"]);
    "axis" => Keywords(&["block", "inline"]);
    "gap" => Pair;
    "align" => Keywords(ALIGN);
    "distribute" => Keywords(&["start", "center", "end", "space-between", "space-around", "space-evenly"]);
    "wrap" => Keywords(&["wrap", "nowrap"]);
    "grow" => Number;
    "shrink" => Number;
    "basis" => Size;
    "columns" => Tracks;
    "rows" => Tracks;
    "areas" => Areas;
    "subgrid" => Keywords(&["none", "columns", "rows", "both"]);
    "area" => Name;
    "column" => GridLine;
    "row" => GridLine;
    "place" => Place;
    "inline-size" => Size;
    "block-size" => Size;
    "min-inline-size" => Size;
    "min-block-size" => Size;
    "max-inline-size" => Size;
    "max-block-size" => Size;
    "padding" => Spacing;
    "padding-block" => Pair;
    "padding-inline" => Pair;
    "padding-block-start" => Length;
    "padding-block-end" => Length;
    "padding-inline-start" => Length;
    "padding-inline-end" => Length;
    "border" => Border;
    "border-width" => Spacing;
    "border-style" => Keywords(&["none", "solid", "dashed", "dotted", "double"]);
    "border-color" => Color;
    "border-radius" => Spacing;
    "outline" => Border;
    "outline-offset" => Length;
    "overflow" => Keywords(&["visible", "clip", "scroll", "auto"]);
    "snap" => Names;
    "scroll-padding" => Spacing;
    "position" => Keywords(&["static", "sticky"]);
    "inset-block-start" => Length;
    "inset-block-end" => Length;
    "inset-inline-start" => Length;
    "inset-inline-end" => Length;
    "anchor" => Name;
    "fallback" => Names;
    "font-size" => Length;
    "font-weight" => FontWeight;
    "font-family" => FontFamily;
    "font-style" => Keywords(&["normal", "italic"]);
    "line-height" => LineHeight;
    "letter-spacing" => Length;
    "color" => Color;
    "accent" => Color;
    "text-align" => Keywords(&["start", "center", "end", "justify"]);
    "text-wrap" => Keywords(&["wrap", "nowrap", "balance", "pretty"]);
    "text-decoration" => Keywords(&["none", "underline", "line-through"]);
    "direction" => Keywords(&["auto", "ltr", "rtl"]);
    "background" => Color;
    "opacity" => Number;
    "visibility" => Keywords(&["visible", "hidden"]);
    "cursor" => Name;
    "transition" => Transition;
    "animation" => Transition;
};

pub(crate) fn lookup(name: &str) -> Option<&'static PropDef> {
    PROPS.iter().find(|p| p.name == name)
}

/// Why an unknown property name is unknown, when the standard removed it on purpose.
pub(crate) fn unknown(name: &str) -> String {
    let physical =
        |logical: &str| format!("there is no `{name}`: directions are logical, so use `{logical}`");
    match name {
        "margin" | "margin-block" | "margin-inline" | "margin-left" | "margin-right"
        | "margin-top" | "margin-bottom" => format!(
            "there is no `{name}`: space between siblings is the parent's `gap`, and space around content is the box's own `padding`"
        ),
        "padding-left" => physical("padding-inline-start"),
        "padding-right" => physical("padding-inline-end"),
        "padding-top" => physical("padding-block-start"),
        "padding-bottom" => physical("padding-block-end"),
        "width" => physical("inline-size"),
        "height" => physical("block-size"),
        "min-width" => physical("min-inline-size"),
        "max-width" => physical("max-inline-size"),
        "min-height" => physical("min-block-size"),
        "max-height" => physical("max-block-size"),
        "left" => physical("inset-inline-start"),
        "right" => physical("inset-inline-end"),
        "top" => physical("inset-block-start"),
        "bottom" => physical("inset-block-end"),
        "text-align-last" | "float" | "clear" => format!("there is no `{name}`"),
        "z-index" => "there is no `z-index`: popovers, menus and dialogs render in the top layer, and a `layer` paints in source order".into(),
        "box-sizing" => "there is no `box-sizing`: every box is border-box sized".into(),
        "flex-direction" => "there is no `flex-direction`: use `axis` on a stack".into(),
        "justify-content" => "there is no `justify-content`: use `distribute` on a stack".into(),
        "align-items" => "there is no `align-items`: use `align`".into(),
        "grid-template-columns" => "there is no `grid-template-columns`: use `columns`".into(),
        "grid-template-rows" => "there is no `grid-template-rows`: use `rows`".into(),
        "grid-template-areas" => "there is no `grid-template-areas`: use `areas`".into(),
        "grid-area" => "there is no `grid-area`: use `area`".into(),
        "flex-grow" | "flex-shrink" | "flex-basis" | "flex" => {
            "there is no `flex`: stack children take `grow`, `shrink` and `basis`".into()
        }
        _ => format!("unknown property `{name}`"),
    }
}

/// Token shapes known so far, by name without the `$`.
pub(crate) type TokenShapes = HashMap<String, Shape>;

/// The shape of a term, or why it has none.
pub(crate) fn shape(v: &Val, tokens: Option<&TokenShapes>) -> Result<Option<Shape>, String> {
    Ok(Some(match v {
        Val::Num(_, u) => match u {
            Unit::None => Shape::Number,
            Unit::Percent => Shape::Percent,
            Unit::Fr => Shape::Fr,
            Unit::Ms | Unit::S => Shape::Duration,
            Unit::Deg => Shape::Angle,
            _ => Shape::Length,
        },
        Val::Hex(_) => Shape::Color,
        Val::Func(name, _) => match name.as_str() {
            "oklch" | "rgb" | "rgba" | "color-mix" | "light-dark" => Shape::Color,
            "font" => Shape::Font,
            _ => Shape::Other,
        },
        Val::Ident(i) if i == "currentcolor" || i == "transparent" => Shape::Color,
        Val::Ident(_) | Val::Str(_) | Val::Named(..) => Shape::Other,
        Val::Token(name) => match tokens {
            None => return Ok(None),
            Some(t) => match t.get(name) {
                Some(s) => *s,
                None => return Err(format!("unknown token `${name}`")),
            },
        },
        Val::Neg(x) => return shape(x, tokens),
        Val::Bin(a, op, b) => {
            let (Some(l), Some(r)) = (shape(a, tokens)?, shape(b, tokens)?) else {
                return Ok(None);
            };
            let lenish = |s: Shape| matches!(s, Shape::Length | Shape::Percent);
            return Ok(Some(match op {
                Op::Add | Op::Sub => {
                    if lenish(l) && lenish(r) {
                        Shape::Length
                    } else if l == r && matches!(l, Shape::Number | Shape::Duration) {
                        l
                    } else {
                        return Err(format!(
                            "can't {} {} and {}",
                            if *op == Op::Add { "add" } else { "subtract" },
                            l.describe(),
                            r.describe()
                        ));
                    }
                }
                Op::Mul => match (l, r) {
                    (Shape::Number, x) | (x, Shape::Number) => x,
                    _ => {
                        return Err(format!(
                            "can't multiply {} by {}",
                            l.describe(),
                            r.describe()
                        ));
                    }
                },
                Op::Div => match (l, r) {
                    (x, Shape::Number) => x,
                    _ => {
                        return Err(format!("can't divide {} by {}", l.describe(), r.describe()));
                    }
                },
            }));
        }
    }))
}

/// Shows a term the way it was written, for error messages.
pub(crate) fn show(v: &Val) -> String {
    match v {
        Val::Num(n, u) => {
            let unit = match u {
                Unit::None => "",
                Unit::Px => "px",
                Unit::Rem => "rem",
                Unit::Em => "em",
                Unit::Ch => "ch",
                Unit::Lh => "lh",
                Unit::Percent => "%",
                Unit::Fr => "fr",
                Unit::Cqi => "cqi",
                Unit::Cqb => "cqb",
                Unit::Ms => "ms",
                Unit::S => "s",
                Unit::Deg => "deg",
            };
            format!("{n}{unit}")
        }
        Val::Ident(i) => i.clone(),
        Val::Str(s) => format!("\"{s}\""),
        Val::Hex(h) => format!("#{h}"),
        Val::Token(t) => format!("${t}"),
        Val::Func(f, _) => format!("{f}(...)"),
        Val::Named(n, _) => format!("{n}: ..."),
        Val::Bin(a, op, b) => {
            let o = match op {
                Op::Add => "+",
                Op::Sub => "-",
                Op::Mul => "*",
                Op::Div => "/",
            };
            format!("{} {o} {}", show(a), show(b))
        }
        Val::Neg(x) => format!("-{}", show(x)),
    }
}

fn list(words: &[&str]) -> String {
    match words {
        [] => String::new(),
        [one] => one.to_string(),
        _ => format!(
            "{} or {}",
            words[..words.len() - 1].join(", "),
            words[words.len() - 1]
        ),
    }
}

const SIZE_WORDS: &[&str] = &["auto", "fit", "fill", "min-content", "max-content"];
const PLACE_WORDS: &[&str] = &[
    "start",
    "center",
    "end",
    "stretch",
    "baseline",
    "block-start",
    "block-end",
    "inline-start",
    "inline-end",
];

/// Checks a declaration's value against its property's type. Token shapes are checked
/// only when `tokens` is given.
pub(crate) fn check(
    def: &PropDef,
    groups: &[Vec<Val>],
    tokens: Option<&TokenShapes>,
) -> Result<(), String> {
    let name = def.name;
    let single = || -> Option<&Val> {
        match groups {
            [g] if g.len() == 1 => Some(&g[0]),
            _ => None,
        }
    };
    let found = |v: &Val| format!("found `{}`", show(v));
    let all = || groups.iter().flatten();
    let first_bad = |ok: &dyn Fn(&Val) -> Result<bool, String>| -> Result<Option<String>, String> {
        for v in all() {
            if !ok(v)? {
                return Ok(Some(found(v)));
            }
        }
        Ok(None)
    };
    let is_len = |v: &Val| -> Result<bool, String> {
        Ok(match shape(v, tokens)? {
            None => true,
            Some(Shape::Length | Shape::Percent) => true,
            Some(Shape::Number) => matches!(v, Val::Num(n, _) if *n == 0.0),
            _ => false,
        })
    };
    let takes = |what: &str, why: String| Err(format!("`{name}` takes {what}, {why}"));
    let count = |lo: usize, hi: usize, what: &str| -> Result<(), String> {
        let n = groups.first().map_or(0, Vec::len);
        if groups.len() != 1 || n < lo || n > hi {
            return Err(format!("`{name}` takes {what}"));
        }
        Ok(())
    };
    match def.kind {
        Keywords(words) => match single() {
            Some(Val::Ident(w)) if words.contains(&w.as_str()) => Ok(()),
            Some(Val::Ident(w)) if name == "position" && (w == "absolute" || w == "fixed") => {
                Err(format!(
                    "there is no `position: {w}`: put overlapping children in a `layer`, and popovers in the top layer with `anchor`"
                ))
            }
            Some(v) => takes(&list(words), found(v)),
            None => takes(&list(words), "found several values".into()),
        },
        Length => match single() {
            Some(v) if is_len(v)? => Ok(()),
            Some(v) => takes("a length", found(v)),
            None => takes("one length", "found several values".into()),
        },
        Size => match single() {
            Some(Val::Ident(w)) if SIZE_WORDS.contains(&w.as_str()) => Ok(()),
            Some(v) if !matches!(v, Val::Ident(_)) && is_len(v)? => Ok(()),
            Some(v) => takes(
                &format!("a length, a percentage or {}", list(SIZE_WORDS)),
                found(v),
            ),
            None => takes("one size", "found several values".into()),
        },
        Spacing | Pair => {
            let hi = if def.kind == Spacing { 4 } else { 2 };
            if let Some(bad) = first_bad(&is_len)? {
                return takes("a length", bad);
            }
            count(1, hi, &format!("one to {hi} lengths"))
        }
        Number => match single() {
            Some(v) if matches!(shape(v, tokens)?, Some(Shape::Number) | None) => Ok(()),
            Some(v) => takes("a number", found(v)),
            None => takes("one number", "found several values".into()),
        },
        LineHeight => match single() {
            Some(Val::Ident(w)) if w == "normal" => Ok(()),
            Some(v) if matches!(shape(v, tokens)?, Some(Shape::Number) | None) || is_len(v)? => {
                Ok(())
            }
            Some(v) => takes("a number or a length", found(v)),
            None => takes("one value", "found several values".into()),
        },
        FontWeight => match single() {
            Some(Val::Ident(w)) if w == "normal" || w == "bold" => Ok(()),
            Some(v) if matches!(shape(v, tokens)?, Some(Shape::Number) | None) => Ok(()),
            Some(v) => takes("normal, bold or a number", found(v)),
            None => takes("one weight", "found several values".into()),
        },
        FontFamily => {
            for g in groups {
                for v in g {
                    let ok = matches!(v, Val::Str(_) | Val::Ident(_))
                        || matches!(shape(v, tokens)?, Some(Shape::Font) | None);
                    if !ok {
                        return takes("font names", found(v));
                    }
                }
            }
            Ok(())
        }
        Color => match single() {
            Some(v) if matches!(shape(v, tokens)?, Some(Shape::Color) | None) => Ok(()),
            Some(Val::Ident(w)) => takes(
                "a color",
                format!(
                    "found `{w}` (colors are written as oklch(), rgb(), hex, color-mix() or light-dark())"
                ),
            ),
            Some(v) => takes("a color", found(v)),
            None => takes("one color", "found several values".into()),
        },
        Border => {
            if matches!(single(), Some(Val::Ident(w)) if w == "none") {
                return Ok(());
            }
            const STYLES: &[&str] = &["none", "solid", "dashed", "dotted", "double"];
            for v in all() {
                let ok = match v {
                    Val::Ident(w) if STYLES.contains(&w.as_str()) => true,
                    _ => is_len(v)? || matches!(shape(v, tokens)?, Some(Shape::Color)),
                };
                if !ok {
                    return takes("a width, a line style and a color", found(v));
                }
            }
            count(1, 3, "a width, a line style and a color")
        }
        Tracks => {
            fn track(v: &Val, tokens: Option<&TokenShapes>) -> Result<bool, String> {
                Ok(match v {
                    Val::Ident(w) => ["auto", "min-content", "max-content"].contains(&w.as_str()),
                    Val::Func(f, args) if f == "repeat" => {
                        args.len() == 2
                            && matches!(args[0][..], [Val::Num(n, Unit::None)] if n >= 1.0 && n.fract() == 0.0)
                            && args[1].iter().all(|t| track(t, tokens).unwrap_or(false))
                    }
                    _ => matches!(
                        shape(v, tokens)?,
                        Some(Shape::Length | Shape::Percent | Shape::Fr) | None
                    ),
                })
            }
            if groups.len() != 1 {
                return takes("a list of tracks", "found commas".into());
            }
            for v in &groups[0] {
                if !track(v, tokens)? {
                    return takes(
                        "tracks (lengths, fractions, auto, min-content, max-content or repeat())",
                        found(v),
                    );
                }
            }
            Ok(())
        }
        Areas => {
            let mut width = None;
            for v in all() {
                let Val::Str(s) = v else {
                    return takes("one quoted string per row", found(v));
                };
                let n = s.split_whitespace().count();
                if *width.get_or_insert(n) != n {
                    return Err("every row of `areas` needs the same number of cells".into());
                }
            }
            if groups.len() != 1 {
                return takes("quoted rows separated by spaces", "found commas".into());
            }
            Ok(())
        }
        Name => match single() {
            Some(Val::Ident(_)) => Ok(()),
            Some(v) => takes("a name", found(v)),
            None => takes("one name", "found several values".into()),
        },
        Names => {
            for v in all() {
                if !matches!(v, Val::Ident(_)) {
                    return takes("names", found(v));
                }
            }
            Ok(())
        }
        GridLine => grid_line(groups)
            .map(|_| ())
            .map_err(|_| format!("`{name}` takes a line number, `a / b`, `span n` or `auto`")),
        Place => {
            for v in all() {
                if !matches!(v, Val::Ident(w) if PLACE_WORDS.contains(&w.as_str())) {
                    return takes(&list(&PLACE_WORDS[..5]), found(v));
                }
            }
            count(1, 2, "one or two alignments")
        }
        Transition => {
            for v in all() {
                let ok = matches!(v, Val::Ident(_) | Val::Func(..))
                    || matches!(
                        shape(v, tokens)?,
                        Some(Shape::Duration | Shape::Number) | None
                    );
                if !ok {
                    return takes("property names, durations and easing", found(v));
                }
            }
            Ok(())
        }
    }
}

/// A grid line placement: start line, span, end line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GridLine {
    pub start: Option<i32>,
    pub span: Option<u32>,
    pub end: Option<i32>,
}

fn int(v: &Val) -> Option<i32> {
    match v {
        Val::Num(n, Unit::None) if n.fract() == 0.0 => Some(*n as i32),
        Val::Neg(x) => int(x).map(|n| -n),
        _ => None,
    }
}

/// Reads `n`, `a / b`, `span n`, `a / span n` or `auto`.
pub(crate) fn grid_line(groups: &[Vec<Val>]) -> Result<GridLine, ()> {
    let [g] = groups else { return Err(()) };
    let span = |v: &Val| match int(v) {
        Some(n) if n >= 1 => Ok(n as u32),
        _ => Err(()),
    };
    match &g[..] {
        [Val::Ident(w)] if w == "auto" => Ok(GridLine::default()),
        [v] => match v {
            Val::Bin(a, Op::Div, b) => Ok(GridLine {
                start: Some(int(a).ok_or(())?),
                end: Some(int(b).ok_or(())?),
                span: None,
            }),
            _ => Ok(GridLine {
                start: Some(int(v).ok_or(())?),
                ..GridLine::default()
            }),
        },
        [Val::Ident(w), n] if w == "span" => Ok(GridLine {
            span: Some(span(n)?),
            ..GridLine::default()
        }),
        [Val::Bin(a, Op::Div, b), n] if matches!(&**b, Val::Ident(w) if w == "span") => {
            Ok(GridLine {
                start: Some(int(a).ok_or(())?),
                span: Some(span(n)?),
                end: None,
            })
        }
        _ => Err(()),
    }
}
