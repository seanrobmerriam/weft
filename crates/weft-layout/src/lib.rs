//! The constraint pass: stack and grid, flow and text, layer.
//!
//! Layout passes constraints down and sizes up, and each parent places its children.
//! Every box is border-box sized, there are no margins, and directions are logical
//! (this slice lays out horizontal, left-to-right text: inline is x and block is y).
//! An element's style is computed under the inline constraint its parent passes down,
//! which is what container queries read.
//!
//! Text is measured through [`Measure`]. [`FixedMetrics`] gives every character half the
//! font size, so layouts are deterministic everywhere and snapshots diff cleanly.

use std::rc::Rc;

use weft_style::{
    Align, Axis, Computed, Display, Distribute, NodeId, NodeKind, Size, Styles, TextAlign,
    TextWrap, Track, Tree,
};

/// Measures text.
pub trait Measure {
    /// The advance width of `text` set in `style`'s font.
    fn width(&self, text: &str, style: &Computed) -> f32;
}

/// Deterministic test metrics: every character advances half the font size, plus the
/// letter spacing.
#[derive(Debug, Clone, Copy, Default)]
pub struct FixedMetrics;

impl Measure for FixedMetrics {
    fn width(&self, text: &str, style: &Computed) -> f32 {
        let n = text.chars().count() as f32;
        n * (style.font_size * 0.5 + style.letter_spacing)
    }
}

/// A laid-out box, in absolute coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutBox {
    /// The element; `None` for a line or an anonymous box around loose text.
    pub node: Option<NodeId>,
    pub label: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub children: Vec<LayoutBox>,
    /// A line's text.
    pub text: Option<String>,
    /// The computed style the box paints with; a line has its flow box's style.
    pub style: Option<Rc<Computed>>,
}

impl LayoutBox {
    /// The box for an element, searching depth first.
    pub fn find(&self, node: NodeId) -> Option<&LayoutBox> {
        if self.node == Some(node) {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(node))
    }

    fn shift(&mut self, dx: f32, dy: f32) {
        self.x += dx;
        self.y += dy;
        for c in &mut self.children {
            c.shift(dx, dy);
        }
    }

    /// The layout tree as indented text: `label x,y wxh`, with each line's text quoted.
    /// Numbers are rounded to hundredths of a pixel.
    pub fn snapshot(&self, _tree: &Tree) -> String {
        let mut out = String::new();
        self.write(0, &mut out);
        out
    }

    fn write(&self, depth: usize, out: &mut String) {
        out.push_str(&"  ".repeat(depth));
        out.push_str(&format!(
            "{} {},{} {}x{}",
            self.label,
            num(self.x),
            num(self.y),
            num(self.w),
            num(self.h)
        ));
        if let Some(t) = &self.text {
            out.push_str(&format!(" {t:?}"));
        }
        out.push('\n');
        for c in &self.children {
            c.write(depth + 1, out);
        }
    }
}

fn num(v: f32) -> String {
    let s = format!("{:.2}", (v * 100.0).round() / 100.0);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// Lays out `root` and its subtree in `inline_size` pixels, with the test metrics.
pub fn layout(tree: &Tree, styles: &Styles<'_>, root: NodeId, inline_size: f32) -> LayoutBox {
    layout_with(tree, styles, root, inline_size, &FixedMetrics)
}

/// Lays out `root` and its subtree in `inline_size` pixels.
pub fn layout_with(
    tree: &Tree,
    styles: &Styles<'_>,
    root: NodeId,
    inline_size: f32,
    measure: &dyn Measure,
) -> LayoutBox {
    let e = Engine {
        tree,
        styles,
        m: measure,
    };
    let style = styles.compute(root, None, Some(inline_size));
    let item = Item {
        node: Some(root),
        texts: Vec::new(),
        style,
    };
    e.layout(&item, inline_size, Fit::Stretch, None, None)
}

/// Elements that sit inside a line of a `flow` box instead of starting a block.
const INLINE: &[&str] = &[
    "em", "strong", "mark", "sub", "sup", "kbd", "abbr", "time", "link", "code", "break",
];

/// How `inline-size: auto` resolves.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Fit {
    /// Fill the space offered.
    Stretch,
    /// Shrink to fit the content.
    Content,
}

/// Something a container lays out: an element, or loose text in an anonymous flow box.
struct Item {
    node: Option<NodeId>,
    texts: Vec<NodeId>,
    style: Computed,
}

/// A piece of inline content, with the index of its style in the segment's styles.
enum Run {
    Text(String, usize),
    Break,
}

struct Engine<'a, 't> {
    tree: &'a Tree,
    styles: &'a Styles<'t>,
    m: &'a dyn Measure,
}

const EPS: f32 = 0.01;

impl Engine<'_, '_> {
    fn is_inline(&self, node: NodeId) -> bool {
        self.tree.tag(node).is_some_and(|t| INLINE.contains(&t))
    }

    fn label(&self, item: &Item) -> String {
        let Some(node) = item.node else {
            return "anon".into();
        };
        let el = self.tree.element_data(node).expect("an element");
        let mut s = el.tag.clone();
        if let Some(id) = &el.id {
            s.push('#');
            s.push_str(id);
        }
        for c in &el.classes {
            s.push('.');
            s.push_str(c);
        }
        s
    }

    /// The items a stack, grid or layer lays out: element children that display, and
    /// runs of loose text that aren't only whitespace.
    fn items(&self, node: NodeId, style: &Computed, avail: f32) -> Vec<Item> {
        let mut out = Vec::new();
        let mut texts: Vec<NodeId> = Vec::new();
        let flush = |texts: &mut Vec<NodeId>, out: &mut Vec<Item>| {
            let blank = texts
                .iter()
                .all(|&t| self.tree.text_of(t).is_some_and(|s| s.trim().is_empty()));
            if !texts.is_empty() && !blank {
                let mut s = self.styles.compute(texts[0], Some(style), Some(avail));
                s.display = Display::Flow;
                out.push(Item {
                    node: None,
                    texts: std::mem::take(texts),
                    style: s,
                });
            }
            texts.clear();
        };
        for &c in self.tree.children(node) {
            match &self.tree.node(c).kind {
                NodeKind::Text(_) => texts.push(c),
                NodeKind::Element(_) => {
                    flush(&mut texts, &mut out);
                    let s = self.styles.compute(c, Some(style), Some(avail));
                    if s.display != Display::None {
                        out.push(Item {
                            node: Some(c),
                            texts: Vec::new(),
                            style: s,
                        });
                    }
                }
            }
        }
        flush(&mut texts, &mut out);
        out
    }

    /// The nodes inside an item, for flow content.
    fn content<'i>(&'i self, item: &'i Item) -> &'i [NodeId] {
        match item.node {
            Some(n) => self.tree.children(n),
            None => &item.texts,
        }
    }

    fn size(&self, s: Size, avail: f32, min: f32, max: f32) -> Option<f32> {
        match s {
            Size::Auto => None,
            Size::Fill => Some(avail),
            Size::Fit => Some(avail.max(min).min(max)),
            Size::MinContent => Some(min),
            Size::MaxContent => Some(max),
            other => other.resolve(Some(avail)),
        }
    }

    /// The border-box inline size of an item.
    fn used_inline(&self, item: &Item, avail: f32, fit: Fit, forced: Option<f32>) -> f32 {
        let s = &item.style;
        let extras = s.padding.inline() + s.border.inline();
        let content_word = |z: Size| matches!(z, Size::Fit | Size::MinContent | Size::MaxContent);
        let needs_content = forced.is_none()
            && (content_word(s.inline_size)
                || (s.inline_size == Size::Auto && fit == Fit::Content)
                || content_word(s.min_inline_size)
                || content_word(s.max_inline_size));
        let (min_c, max_c) = if needs_content {
            self.intrinsic(item, avail)
        } else {
            (0.0, 0.0)
        };
        let mut w = match forced {
            Some(f) => f,
            None => match self.size(s.inline_size, avail, min_c, max_c) {
                Some(w) => w,
                None => match fit {
                    Fit::Stretch => avail,
                    Fit::Content => avail.max(min_c).min(max_c),
                },
            },
        };
        if let Some(mx) = self.size(s.max_inline_size, avail, min_c, max_c) {
            w = w.min(mx);
        }
        if let Some(mn) = self.size(s.min_inline_size, avail, min_c, max_c) {
            w = w.max(mn);
        }
        w.max(extras)
    }

    /// Lays out an item at the origin. `forced` sets its inline size (grid areas and
    /// inline stacks); `block` is a definite block size the container gives it.
    fn layout(
        &self,
        item: &Item,
        avail: f32,
        fit: Fit,
        forced: Option<f32>,
        block: Option<f32>,
    ) -> LayoutBox {
        let s = &item.style;
        let w = self.used_inline(item, avail, fit, forced);
        let inner_w = (w - s.padding.inline() - s.border.inline()).max(0.0);
        let extras_b = s.padding.block() + s.border.block();
        let clamp_b = |h: f32| {
            let mut h = h;
            if let Some(mx) = s.max_block_size.resolve(None) {
                h = h.min(mx);
            }
            if let Some(mn) = s.min_block_size.resolve(None) {
                h = h.max(mn);
            }
            h.max(extras_b)
        };
        let definite = s.block_size.resolve(None).or(block).map(clamp_b);
        let inner_h = definite.map(|h| (h - extras_b).max(0.0));
        let (mut children, content_h) = match (item.node, s.display) {
            (_, Display::None) => (Vec::new(), 0.0),
            (_, Display::Flow) | (None, _) => self.flow(item, inner_w),
            (Some(n), Display::Stack) => self.stack(n, s, inner_w, inner_h),
            (Some(n), Display::Grid) => self.grid(n, s, inner_w, inner_h),
            (Some(n), Display::Layer) => self.layer(n, s, inner_w, inner_h),
        };
        let h = definite.unwrap_or_else(|| clamp_b(content_h + extras_b));
        let dx = s.padding.inline_start + s.border.inline_start;
        let dy = s.padding.block_start + s.border.block_start;
        for c in &mut children {
            c.shift(dx, dy);
        }
        LayoutBox {
            node: item.node,
            label: self.label(item),
            x: 0.0,
            y: 0.0,
            w,
            h,
            children,
            text: None,
            style: Some(Rc::new(item.style.clone())),
        }
    }

    // ----- Intrinsic sizes -----

    /// The item's border-box min-content and max-content inline sizes.
    fn intrinsic(&self, item: &Item, avail: f32) -> (f32, f32) {
        let s = &item.style;
        if let Some(px) = s.inline_size.resolve(Some(avail)) {
            return (px, px);
        }
        let extras = s.padding.inline() + s.border.inline();
        let (mn, mx) = match (item.node, s.display) {
            (_, Display::None) => (0.0, 0.0),
            (_, Display::Flow) | (None, _) => self.flow_intrinsic(item, avail),
            (Some(n), Display::Stack) => {
                let items = self.items(n, s, avail);
                let sizes: Vec<(f32, f32)> = items
                    .iter()
                    .map(|i| self.basis_intrinsic(i, avail))
                    .collect();
                if s.axis == Axis::Block {
                    fold_max(&sizes)
                } else {
                    let gaps = s.gap.inline * sizes.len().saturating_sub(1) as f32;
                    let sum_max: f32 = sizes.iter().map(|x| x.1).sum::<f32>() + gaps;
                    let min = if s.wrap {
                        fold_max(&sizes).0
                    } else {
                        sizes.iter().map(|x| x.0).sum::<f32>() + gaps
                    };
                    (min, sum_max)
                }
            }
            (Some(n), Display::Grid) => {
                let items = self.items(n, s, avail);
                let (cols, places) = self.place(s, &items);
                let mut mins = vec![0.0f32; cols.len()];
                let mut maxs = vec![0.0f32; cols.len()];
                for (item, p) in items.iter().zip(&places) {
                    if p.c1 - p.c0 == 1 {
                        let (a, b) = self.intrinsic(item, avail);
                        mins[p.c0] = mins[p.c0].max(a);
                        maxs[p.c0] = maxs[p.c0].max(b);
                    }
                }
                let gaps = s.gap.inline * cols.len().saturating_sub(1) as f32;
                let mut mn = gaps;
                let mut mx = gaps;
                for (i, t) in cols.iter().enumerate() {
                    match t {
                        Track::Length(px) => {
                            mn += px;
                            mx += px;
                        }
                        Track::Percent(_) => {}
                        _ => {
                            mn += mins[i];
                            mx += maxs[i];
                        }
                    }
                }
                (mn, mx)
            }
            (Some(n), Display::Layer) => {
                let items = self.items(n, s, avail);
                let sizes: Vec<(f32, f32)> =
                    items.iter().map(|i| self.intrinsic(i, avail)).collect();
                fold_max(&sizes)
            }
        };
        let (mut mn, mut mx) = (mn + extras, mx + extras);
        if let Some(cap) = s.max_inline_size.resolve(Some(avail)) {
            mn = mn.min(cap);
            mx = mx.min(cap);
        }
        if let Some(floor) = s.min_inline_size.resolve(Some(avail)) {
            mn = mn.max(floor);
            mx = mx.max(floor);
        }
        (mn, mx)
    }

    /// Intrinsic sizes for a stack child, where `basis` stands in for content.
    fn basis_intrinsic(&self, item: &Item, avail: f32) -> (f32, f32) {
        match item.style.basis.resolve(Some(avail)) {
            Some(b) => (b, b),
            None => self.intrinsic(item, avail),
        }
    }

    fn flow_intrinsic(&self, item: &Item, avail: f32) -> (f32, f32) {
        let mut mn = 0.0f32;
        let mut mx = 0.0f32;
        for seg in self.segments(item, avail) {
            match seg {
                Segment::Inline(runs, styles) => {
                    let mut line = 0.0f32;
                    let mut pending = 0.0f32;
                    for tok in self.words(&runs, &styles) {
                        match tok {
                            Tok::Word(_, width) => {
                                mn = mn.max(width);
                                line += pending + width;
                                pending = 0.0;
                            }
                            Tok::Space(width) => {
                                if line > 0.0 {
                                    pending = width;
                                }
                            }
                            Tok::Break => {
                                mx = mx.max(line);
                                line = 0.0;
                                pending = 0.0;
                            }
                        }
                    }
                    mx = mx.max(line);
                }
                Segment::Block(child) => {
                    let (a, b) = self.intrinsic(&child, avail);
                    mn = mn.max(a);
                    mx = mx.max(b);
                }
            }
        }
        (mn, mx)
    }

    // ----- Flow -----

    /// Splits flow content into runs of inline content and block children.
    fn segments(&self, item: &Item, avail: f32) -> Vec<Segment> {
        let mut out = Vec::new();
        let mut runs: Vec<Run> = Vec::new();
        let mut styles: Vec<Computed> = vec![item.style.clone()];
        for &c in self.content(item) {
            match &self.tree.node(c).kind {
                NodeKind::Text(t) => runs.push(Run::Text(t.clone(), 0)),
                NodeKind::Element(_) if self.is_inline(c) => {
                    self.inline_runs(c, 0, avail, &mut runs, &mut styles);
                }
                NodeKind::Element(_) => {
                    let s = self.styles.compute(c, Some(&item.style), Some(avail));
                    if s.display == Display::None {
                        continue;
                    }
                    if !runs.is_empty() {
                        out.push(Segment::Inline(
                            std::mem::take(&mut runs),
                            std::mem::replace(&mut styles, vec![item.style.clone()]),
                        ));
                    }
                    out.push(Segment::Block(Box::new(Item {
                        node: Some(c),
                        texts: Vec::new(),
                        style: s,
                    })));
                }
            }
        }
        if !runs.is_empty() {
            out.push(Segment::Inline(runs, styles));
        }
        // Inline content that is only whitespace makes no line.
        out.retain(|s| match s {
            Segment::Inline(runs, _) => runs.iter().any(|r| match r {
                Run::Text(t, _) => !t.trim().is_empty(),
                Run::Break => true,
            }),
            Segment::Block(_) => true,
        });
        out
    }

    /// The runs inside an inline element, each pointing at the element's own style.
    fn inline_runs(
        &self,
        node: NodeId,
        parent: usize,
        avail: f32,
        runs: &mut Vec<Run>,
        styles: &mut Vec<Computed>,
    ) {
        let s = self
            .styles
            .compute(node, Some(&styles[parent]), Some(avail));
        if s.display == Display::None {
            return;
        }
        if self.tree.tag(node) == Some("break") {
            runs.push(Run::Break);
            return;
        }
        styles.push(s);
        let me = styles.len() - 1;
        for &c in self.tree.children(node) {
            match &self.tree.node(c).kind {
                NodeKind::Text(t) => runs.push(Run::Text(t.clone(), me)),
                NodeKind::Element(_) => self.inline_runs(c, me, avail, runs, styles),
            }
        }
    }

    /// Words, spaces and breaks, with widths. A word can span runs.
    fn words(&self, runs: &[Run], styles: &[Computed]) -> Vec<Tok> {
        let mut out: Vec<Tok> = Vec::new();
        for run in runs {
            let (text, si) = match run {
                Run::Text(t, s) => (t, *s),
                Run::Break => {
                    out.push(Tok::Break);
                    continue;
                }
            };
            let style = &styles[si];
            for ch in text.chars() {
                if ch.is_whitespace() {
                    if !matches!(out.last(), Some(Tok::Space(_))) {
                        out.push(Tok::Space(self.m.width(" ", style)));
                    }
                    continue;
                }
                let mut buf = [0u8; 4];
                let w = self.m.width(ch.encode_utf8(&mut buf), style);
                match out.last_mut() {
                    Some(Tok::Word(pieces, width)) => {
                        match pieces.last_mut() {
                            Some((t, s)) if *s == si => t.push(ch),
                            _ => pieces.push((ch.to_string(), si)),
                        }
                        *width += w;
                    }
                    _ => out.push(Tok::Word(vec![(ch.to_string(), si)], w)),
                }
            }
        }
        out
    }

    fn flow(&self, item: &Item, inner_w: f32) -> (Vec<LayoutBox>, f32) {
        let s = &item.style;
        let shared = Rc::new(s.clone());
        let mut boxes = Vec::new();
        let mut y = 0.0f32;
        let mut first = true;
        for seg in self.segments(item, inner_w) {
            if !first {
                y += s.gap.block;
            }
            first = false;
            match seg {
                Segment::Inline(runs, styles) => {
                    for (text, width, height) in self.lines(s, &runs, &styles, inner_w) {
                        let x = match s.text_align {
                            TextAlign::Center => (inner_w - width) / 2.0,
                            TextAlign::End => inner_w - width,
                            TextAlign::Start | TextAlign::Justify => 0.0,
                        };
                        boxes.push(LayoutBox {
                            node: None,
                            label: "line".into(),
                            x,
                            y,
                            w: width,
                            h: height,
                            children: Vec::new(),
                            text: Some(text),
                            style: Some(shared.clone()),
                        });
                        y += height;
                    }
                }
                Segment::Block(child) => {
                    let mut b = self.layout(&child, inner_w, Fit::Stretch, None, None);
                    b.shift(0.0, y);
                    y += b.h;
                    boxes.push(b);
                }
            }
        }
        (boxes, y)
    }

    /// Breaks inline content into lines: each line's text, width and height.
    fn lines(
        &self,
        s: &Computed,
        runs: &[Run],
        styles: &[Computed],
        inner_w: f32,
    ) -> Vec<(String, f32, f32)> {
        let wrap = s.text_wrap != TextWrap::NoWrap;
        let mut lines = Vec::new();
        let mut text = String::new();
        let mut width = 0.0f32;
        let mut height = s.line_height;
        let mut pending: Option<f32> = None;
        let mut started = false;
        let finish = |text: &mut String,
                      width: &mut f32,
                      height: &mut f32,
                      lines: &mut Vec<(String, f32, f32)>| {
            lines.push((std::mem::take(text), *width, *height));
            *width = 0.0;
            *height = s.line_height;
        };
        for tok in self.words(runs, styles) {
            match tok {
                Tok::Space(w) => {
                    if !text.is_empty() {
                        pending = Some(w);
                    }
                }
                Tok::Break => {
                    finish(&mut text, &mut width, &mut height, &mut lines);
                    pending = None;
                    started = true;
                }
                Tok::Word(pieces, w) => {
                    let space = pending.take().unwrap_or(0.0);
                    if wrap && !text.is_empty() && width + space + w > inner_w + EPS {
                        finish(&mut text, &mut width, &mut height, &mut lines);
                    } else if !text.is_empty() {
                        text.push(' ');
                        width += space;
                    }
                    for (t, si) in &pieces {
                        text.push_str(t);
                        height = height.max(styles[*si].line_height);
                    }
                    width += w;
                    started = true;
                }
            }
        }
        if !text.is_empty() || !started {
            finish(&mut text, &mut width, &mut height, &mut lines);
        }
        lines
    }

    // ----- Stack -----

    fn stack(
        &self,
        node: NodeId,
        s: &Computed,
        inner_w: f32,
        inner_h: Option<f32>,
    ) -> (Vec<LayoutBox>, f32) {
        let items = self.items(node, s, inner_w);
        if s.axis == Axis::Block {
            self.block_stack(s, &items, inner_w, inner_h)
        } else {
            self.inline_stack(s, &items, inner_w, inner_h)
        }
    }

    fn block_stack(
        &self,
        s: &Computed,
        items: &[Item],
        inner_w: f32,
        inner_h: Option<f32>,
    ) -> (Vec<LayoutBox>, f32) {
        let align = s.align.unwrap_or(Align::Stretch);
        let fit = if align == Align::Stretch {
            Fit::Stretch
        } else {
            Fit::Content
        };
        let mut boxes: Vec<LayoutBox> = items
            .iter()
            .map(|i| self.layout(i, inner_w, fit, None, None))
            .collect();
        let gaps = s.gap.block * boxes.len().saturating_sub(1) as f32;
        let used: f32 = boxes.iter().map(|b| b.h).sum::<f32>() + gaps;
        let free = inner_h.map_or(0.0, |h| h - used);
        let grow: f32 = items.iter().map(|i| i.style.grow).sum();
        let grown = free > 0.0 && grow > 0.0;
        if grown {
            for (b, i) in boxes.iter_mut().zip(items) {
                b.h += free * i.style.grow / grow;
            }
        }
        let spare = if grown { 0.0 } else { free.max(0.0) };
        let (mut y, between) = distribute(s.distribute, spare, boxes.len(), s.gap.block);
        for b in &mut boxes {
            let x = match align {
                Align::Center => (inner_w - b.w) / 2.0,
                Align::End => inner_w - b.w,
                _ => 0.0,
            };
            b.shift(x, y);
            y += b.h + between;
        }
        (boxes, used + if grown { free } else { 0.0 })
    }

    fn inline_stack(
        &self,
        s: &Computed,
        items: &[Item],
        inner_w: f32,
        inner_h: Option<f32>,
    ) -> (Vec<LayoutBox>, f32) {
        let gap = s.gap.inline;
        // Each child's hypothetical size and the least it can shrink to.
        let sizes: Vec<(f32, f32)> = items
            .iter()
            .map(|i| {
                let st = &i.style;
                let (mn, mx) = self.intrinsic(i, inner_w);
                let basis = st
                    .basis
                    .resolve(Some(inner_w))
                    .or_else(|| st.inline_size.resolve(Some(inner_w)))
                    .unwrap_or(match st.inline_size {
                        Size::MinContent => mn,
                        _ => mx,
                    });
                let floor = st
                    .min_inline_size
                    .resolve(Some(inner_w))
                    .unwrap_or(mn.min(basis));
                (basis, floor)
            })
            .collect();
        // Break into lines.
        let mut lines: Vec<Vec<usize>> = vec![Vec::new()];
        let mut run = 0.0f32;
        for (i, (basis, _)) in sizes.iter().enumerate() {
            let line = lines.last_mut().expect("a line");
            let need = if line.is_empty() {
                *basis
            } else {
                run + gap + basis
            };
            if s.wrap && !line.is_empty() && need > inner_w + EPS {
                lines.push(vec![i]);
                run = *basis;
            } else {
                line.push(i);
                run = need;
            }
        }
        let align = s.align.unwrap_or(Align::Stretch);
        let single = lines.len() == 1;
        let mut boxes: Vec<LayoutBox> = Vec::new();
        let mut y = 0.0f32;
        for (li, line) in lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            if li > 0 {
                y += s.gap.block;
            }
            let gaps = gap * (line.len() - 1) as f32;
            let total: f32 = line.iter().map(|&i| sizes[i].0).sum();
            let free = inner_w - total - gaps;
            let grow: f32 = line.iter().map(|&i| items[i].style.grow).sum();
            let shrink_w: f32 = line
                .iter()
                .map(|&i| items[i].style.shrink * sizes[i].0)
                .sum();
            let widths: Vec<f32> = line
                .iter()
                .map(|&i| {
                    let (basis, floor) = sizes[i];
                    if free > 0.0 && grow > 0.0 {
                        basis + free * items[i].style.grow / grow
                    } else if free < 0.0 && shrink_w > 0.0 {
                        (basis + free * items[i].style.shrink * basis / shrink_w).max(floor)
                    } else {
                        basis
                    }
                })
                .collect();
            let mut line_boxes: Vec<LayoutBox> = line
                .iter()
                .zip(&widths)
                .map(|(&i, &w)| self.layout(&items[i], inner_w, Fit::Content, Some(w), None))
                .collect();
            let natural = line_boxes.iter().map(|b| b.h).fold(0.0, f32::max);
            let cross = match inner_h {
                Some(h) if single => h,
                _ => natural,
            };
            let used: f32 = widths.iter().sum::<f32>() + gaps;
            let spare = if grow > 0.0 {
                0.0
            } else {
                (inner_w - used).max(0.0)
            };
            let (mut x, between) = distribute(s.distribute, spare, line_boxes.len(), gap);
            for (b, &i) in line_boxes.iter_mut().zip(line) {
                let dy = match align {
                    Align::Stretch | Align::Baseline => {
                        if items[i].style.block_size == Size::Auto {
                            b.h = cross;
                        }
                        0.0
                    }
                    Align::Start => 0.0,
                    Align::Center => (cross - b.h) / 2.0,
                    Align::End => cross - b.h,
                };
                b.shift(x, y + dy);
                x += b.w + between;
            }
            boxes.extend(line_boxes);
            y += cross;
        }
        (boxes, y)
    }

    // ----- Grid -----

    /// Places grid items: the column tracks (grown to fit) and each item's cells.
    fn place(&self, s: &Computed, items: &[Item]) -> (Vec<Track>, Vec<Cell>) {
        let mut cols = if s.columns.is_empty() {
            vec![Track::Fr(1.0)]
        } else {
            s.columns.clone()
        };
        let area_w = s.areas.iter().map(Vec::len).max().unwrap_or(0);
        while cols.len() < area_w {
            cols.push(Track::Auto);
        }
        let find_area = |name: &str| -> Option<Cell> {
            let mut cell: Option<Cell> = None;
            for (r, row) in s.areas.iter().enumerate() {
                for (c, n) in row.iter().enumerate() {
                    if n == name {
                        let e = cell.get_or_insert(Cell {
                            r0: r,
                            r1: r + 1,
                            c0: c,
                            c1: c + 1,
                        });
                        e.r0 = e.r0.min(r);
                        e.r1 = e.r1.max(r + 1);
                        e.c0 = e.c0.min(c);
                        e.c1 = e.c1.max(c + 1);
                    }
                }
            }
            cell
        };
        // A line placement as a start index (if fixed) and a span.
        let line = |l: &weft_style::GridLine, n: usize| -> (Option<usize>, usize) {
            let idx = |v: i32| -> usize {
                if v > 0 {
                    (v - 1) as usize
                } else {
                    (n as i32 + v).max(0) as usize
                }
            };
            match (l.start, l.end, l.span) {
                (Some(a), Some(b), _) => {
                    let (a, b) = (idx(a), idx(b));
                    (Some(a.min(b)), (a.max(b) - a.min(b)).max(1))
                }
                (Some(a), None, span) => (Some(idx(a)), span.unwrap_or(1) as usize),
                (None, _, span) => (None, span.unwrap_or(1) as usize),
            }
        };
        let mut occupied: Vec<Vec<bool>> = Vec::new();
        let mut cells = Vec::new();
        let mut cursor = (0usize, 0usize);
        for item in items {
            let st = &item.style;
            let cell = if let Some(c) = st.area.as_deref().and_then(find_area) {
                c
            } else {
                let (c0, cspan) = line(&st.column, cols.len() + 1);
                let (r0, rspan) = line(&st.row, occupied.len().max(s.areas.len()) + 1);
                while cols.len() < c0.unwrap_or(0) + cspan {
                    cols.push(Track::Auto);
                }
                let ncols = cols.len();
                let free = |occ: &Vec<Vec<bool>>, r: usize, c: usize| -> bool {
                    (r..r + rspan).all(|rr| {
                        (c..c + cspan).all(|cc| {
                            occ.get(rr)
                                .is_none_or(|row| !row.get(cc).copied().unwrap_or(false))
                        })
                    })
                };
                let cell = |r: usize, c: usize| Cell {
                    r0: r,
                    r1: r + rspan,
                    c0: c,
                    c1: c + cspan,
                };
                match (r0, c0) {
                    (Some(r), Some(c)) => cell(r, c),
                    (Some(r), None) => {
                        let c = (0..=ncols - cspan)
                            .find(|&c| free(&occupied, r, c))
                            .unwrap_or(0);
                        cell(r, c)
                    }
                    (None, Some(c)) => {
                        let r = (0..).find(|&r| free(&occupied, r, c)).expect("a free row");
                        cell(r, c)
                    }
                    (None, None) => {
                        let (mut r, mut c) = cursor;
                        loop {
                            if c + cspan > ncols {
                                r += 1;
                                c = 0;
                                continue;
                            }
                            if free(&occupied, r, c) {
                                break;
                            }
                            c += 1;
                        }
                        cursor = (r, c + cspan);
                        cell(r, c)
                    }
                }
            };
            while occupied.len() < cell.r1 {
                occupied.push(Vec::new());
            }
            for row in &mut occupied[cell.r0..cell.r1] {
                if row.len() < cell.c1 {
                    row.resize(cell.c1, false);
                }
                for slot in &mut row[cell.c0..cell.c1] {
                    *slot = true;
                }
            }
            cells.push(cell);
        }
        while cols.len() < cells.iter().map(|c| c.c1).max().unwrap_or(0) {
            cols.push(Track::Auto);
        }
        (cols, cells)
    }

    fn grid(
        &self,
        node: NodeId,
        s: &Computed,
        inner_w: f32,
        inner_h: Option<f32>,
    ) -> (Vec<LayoutBox>, f32) {
        let items = self.items(node, s, inner_w);
        let (cols, cells) = self.place(s, &items);
        // Column widths.
        let n = cols.len();
        let gaps_w = s.gap.inline * n.saturating_sub(1) as f32;
        let mut mins = vec![0.0f32; n];
        let mut maxs = vec![0.0f32; n];
        for (item, cell) in items.iter().zip(&cells) {
            let content_sized = !matches!(
                cols[cell.c0],
                Track::Length(_) | Track::Percent(_) | Track::Fr(_)
            );
            if cell.c1 - cell.c0 == 1 && content_sized {
                let (a, b) = self.intrinsic(item, inner_w);
                mins[cell.c0] = mins[cell.c0].max(a);
                maxs[cell.c0] = maxs[cell.c0].max(b);
            }
        }
        let mut widths: Vec<f32> = cols
            .iter()
            .enumerate()
            .map(|(i, t)| match t {
                Track::Length(px) => *px,
                Track::Percent(p) => inner_w * p / 100.0,
                Track::Fr(_) => 0.0,
                Track::MinContent => mins[i],
                Track::Auto | Track::MaxContent => maxs[i],
            })
            .collect();
        let fr: f32 = cols
            .iter()
            .map(|t| if let Track::Fr(f) = t { *f } else { 0.0 })
            .sum();
        let free = inner_w - widths.iter().sum::<f32>() - gaps_w;
        let autos: Vec<usize> = (0..n).filter(|&i| cols[i] == Track::Auto).collect();
        if fr > 0.0 {
            for (i, t) in cols.iter().enumerate() {
                if let Track::Fr(f) = t {
                    widths[i] = free.max(0.0) * f / fr;
                }
            }
        } else if free > 0.0 && !autos.is_empty() {
            for &i in &autos {
                widths[i] += free / autos.len() as f32;
            }
        } else if free < 0.0 && !autos.is_empty() {
            let room: f32 = autos.iter().map(|&i| widths[i] - mins[i]).sum();
            if room > 0.0 {
                let take = (-free).min(room);
                for &i in &autos {
                    widths[i] -= take * (widths[i] - mins[i]) / room;
                }
            }
        }
        let col_x = offsets(&widths, s.gap.inline);
        let span_w = |c: &Cell| {
            widths[c.c0..c.c1].iter().sum::<f32>() + s.gap.inline * (c.c1 - c.c0 - 1) as f32
        };
        // Lay out each item in its column span.
        let mut boxes: Vec<LayoutBox> = items
            .iter()
            .zip(&cells)
            .map(|(item, cell)| {
                let fit = if item.style.place.inline == Align::Stretch {
                    Fit::Stretch
                } else {
                    Fit::Content
                };
                self.layout(item, span_w(cell), fit, None, None)
            })
            .collect();
        // Row heights.
        let nrows = cells
            .iter()
            .map(|c| c.r1)
            .max()
            .unwrap_or(0)
            .max(s.rows.len());
        let row_track = |r: usize| s.rows.get(r).copied().unwrap_or(Track::Auto);
        let fixed_row = |r: usize| matches!(row_track(r), Track::Length(_) | Track::Percent(_));
        let mut heights: Vec<f32> = (0..nrows)
            .map(|r| match row_track(r) {
                Track::Length(px) => px,
                Track::Percent(p) => inner_h.map_or(0.0, |h| h * p / 100.0),
                _ => 0.0,
            })
            .collect();
        for (b, cell) in boxes.iter().zip(&cells) {
            if cell.r1 - cell.r0 == 1 && !fixed_row(cell.r0) {
                heights[cell.r0] = heights[cell.r0].max(b.h);
            }
        }
        for (b, cell) in boxes.iter().zip(&cells) {
            if cell.r1 - cell.r0 > 1 {
                let have = heights[cell.r0..cell.r1].iter().sum::<f32>()
                    + s.gap.block * (cell.r1 - cell.r0 - 1) as f32;
                if b.h > have {
                    heights[cell.r1 - 1] += b.h - have;
                }
            }
        }
        let row_fr: f32 = (0..nrows)
            .map(|r| {
                if let Track::Fr(f) = row_track(r) {
                    f
                } else {
                    0.0
                }
            })
            .sum();
        if let Some(h) = inner_h
            && row_fr > 0.0
        {
            let gaps_h = s.gap.block * nrows.saturating_sub(1) as f32;
            let fixed: f32 = (0..nrows)
                .filter(|&r| !matches!(row_track(r), Track::Fr(_)))
                .map(|r| heights[r])
                .sum();
            let free = (h - fixed - gaps_h).max(0.0);
            for (r, height) in heights.iter_mut().enumerate() {
                if let Track::Fr(f) = row_track(r) {
                    *height = height.max(free * f / row_fr);
                }
            }
        }
        let row_y = offsets(&heights, s.gap.block);
        for ((b, cell), item) in boxes.iter_mut().zip(&cells).zip(&items) {
            let area_w = span_w(cell);
            let area_h = heights[cell.r0..cell.r1].iter().sum::<f32>()
                + s.gap.block * (cell.r1 - cell.r0 - 1) as f32;
            let dx = match item.style.place.inline {
                Align::Center => (area_w - b.w) / 2.0,
                Align::End => area_w - b.w,
                _ => 0.0,
            };
            let dy = match item.style.place.block {
                Align::Stretch | Align::Baseline => {
                    if item.style.block_size == Size::Auto {
                        b.h = area_h;
                    }
                    0.0
                }
                Align::Start => 0.0,
                Align::Center => (area_h - b.h) / 2.0,
                Align::End => area_h - b.h,
            };
            b.shift(col_x[cell.c0] + dx, row_y[cell.r0] + dy);
        }
        let total = heights.iter().sum::<f32>() + s.gap.block * nrows.saturating_sub(1) as f32;
        (boxes, total)
    }

    // ----- Layer -----

    fn layer(
        &self,
        node: NodeId,
        s: &Computed,
        inner_w: f32,
        inner_h: Option<f32>,
    ) -> (Vec<LayoutBox>, f32) {
        let items = self.items(node, s, inner_w);
        let mut boxes: Vec<LayoutBox> = items
            .iter()
            .map(|i| {
                let fit = if i.style.place.inline == Align::Stretch {
                    Fit::Stretch
                } else {
                    Fit::Content
                };
                self.layout(i, inner_w, fit, None, None)
            })
            .collect();
        let cell = inner_h.unwrap_or_else(|| boxes.iter().map(|b| b.h).fold(0.0, f32::max));
        for (b, i) in boxes.iter_mut().zip(&items) {
            let dx = match i.style.place.inline {
                Align::Center => (inner_w - b.w) / 2.0,
                Align::End => inner_w - b.w,
                _ => 0.0,
            };
            let dy = match i.style.place.block {
                Align::Stretch | Align::Baseline => {
                    if i.style.block_size == Size::Auto {
                        b.h = cell;
                    }
                    0.0
                }
                Align::Start => 0.0,
                Align::Center => (cell - b.h) / 2.0,
                Align::End => cell - b.h,
            };
            b.shift(dx, dy);
        }
        (boxes, cell)
    }
}

enum Segment {
    /// Inline runs and the styles they point at.
    Inline(Vec<Run>, Vec<Computed>),
    Block(Box<Item>),
}

enum Tok {
    /// A word's pieces (one per style it crosses, by style index) and its width.
    Word(Vec<(String, usize)>, f32),
    Space(f32),
    Break,
}

/// A grid item's cells: rows `r0..r1` and columns `c0..c1`.
#[derive(Debug, Clone, Copy)]
struct Cell {
    r0: usize,
    r1: usize,
    c0: usize,
    c1: usize,
}

fn fold_max(sizes: &[(f32, f32)]) -> (f32, f32) {
    sizes
        .iter()
        .fold((0.0f32, 0.0f32), |(a, b), (x, y)| (a.max(*x), b.max(*y)))
}

fn offsets(sizes: &[f32], gap: f32) -> Vec<f32> {
    let mut out = Vec::with_capacity(sizes.len());
    let mut at = 0.0;
    for s in sizes {
        out.push(at);
        at += s + gap;
    }
    out
}

/// Where the first child starts and the space between children, for spare main-axis
/// space under a `distribute` value.
fn distribute(d: Distribute, spare: f32, n: usize, gap: f32) -> (f32, f32) {
    if n == 0 || spare <= 0.0 {
        return (0.0, gap);
    }
    let n = n as f32;
    match d {
        Distribute::Start => (0.0, gap),
        Distribute::Center => (spare / 2.0, gap),
        Distribute::End => (spare, gap),
        Distribute::SpaceBetween if n > 1.0 => (0.0, gap + spare / (n - 1.0)),
        Distribute::SpaceBetween => (0.0, gap),
        Distribute::SpaceAround => (spare / n / 2.0, gap + spare / n),
        Distribute::SpaceEvenly => (spare / (n + 1.0), gap + spare / (n + 1.0)),
    }
}
