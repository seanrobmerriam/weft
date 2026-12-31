//! Display lists and the deterministic software rasterizer.

use weft_render::{Canvas, Item, Rgba, display_list, encode_png, paint, scale_items, to_rgba};
use weft_style::Color;

fn close(a: Rgba, b: Rgba) -> bool {
    a.0.iter().zip(b.0.iter()).all(|(x, y)| x.abs_diff(*y) <= 2)
}

#[test]
fn oklch_converts_to_srgb() {
    let red = to_rgba(&Color::Oklch(0.627955, 0.257683, 29.2339, 1.0));
    assert!(close(red, Rgba([255, 0, 0, 255])), "{red:?}");
    assert_eq!(
        to_rgba(&Color::Oklch(1.0, 0.0, 0.0, 1.0)),
        Rgba([255, 255, 255, 255])
    );
    assert_eq!(
        to_rgba(&Color::Oklch(0.0, 0.0, 0.0, 1.0)),
        Rgba([0, 0, 0, 255])
    );
    assert_eq!(
        to_rgba(&Color::Rgb(255.0, 128.0, 0.0, 1.0)),
        Rgba([255, 128, 0, 255])
    );
    assert_eq!(to_rgba(&Color::Transparent).0[3], 0);
}

#[test]
fn color_mix_mixes_in_oklab() {
    let black = Color::Oklch(0.0, 0.0, 0.0, 1.0);
    let white = Color::Oklch(1.0, 0.0, 0.0, 1.0);
    let grey = to_rgba(&Color::Mix(Box::new(black), Box::new(white), 50.0));
    // OKLab lightness 0.5 is about sRGB 99.
    assert!(close(grey, Rgba([99, 99, 99, 255])), "{grey:?}");
}

#[test]
fn a_filled_rect_covers_whole_and_partial_pixels() {
    let mut c = Canvas::new(4, 2, Rgba([255, 255, 255, 255]));
    c.fill_rect(1.0, 0.0, 2.5, 1.0, Rgba([0, 0, 0, 255]));
    assert_eq!(c.pixel(0, 0), Rgba([255, 255, 255, 255]));
    assert_eq!(c.pixel(1, 0), Rgba([0, 0, 0, 255]));
    assert_eq!(c.pixel(2, 0), Rgba([0, 0, 0, 255]));
    // Half covered: halfway to black.
    assert!(
        close(c.pixel(3, 0), Rgba([128, 128, 128, 255])),
        "{:?}",
        c.pixel(3, 0)
    );
    assert_eq!(c.pixel(1, 1), Rgba([255, 255, 255, 255]));
}

#[test]
fn translucent_colors_blend_over() {
    let mut c = Canvas::new(1, 1, Rgba([255, 255, 255, 255]));
    c.fill_rect(0.0, 0.0, 1.0, 1.0, Rgba([0, 0, 0, 128]));
    assert!(
        close(c.pixel(0, 0), Rgba([127, 127, 127, 255])),
        "{:?}",
        c.pixel(0, 0)
    );
}

#[test]
fn text_draws_glyphs_in_the_fixed_metrics_cell() {
    let mut c = Canvas::new(16, 16, Rgba([255, 255, 255, 255]));
    // One "I" at 24px: an advance of 12px.
    c.text(0.0, 0.0, 16.0, 24.0, "I", Rgba([0, 0, 0, 255]));
    let dark = (0..16)
        .flat_map(|y| (0..16).map(move |x| (x, y)))
        .filter(|&(x, y)| c.pixel(x, y).0[0] < 128)
        .count();
    assert!(dark > 10, "{dark} dark pixels");
    // Nothing is drawn past the glyph's advance.
    assert!((0..16).all(|y| c.pixel(13, y) == Rgba([255, 255, 255, 255])));
}

#[test]
fn png_files_are_well_formed() {
    let c = Canvas::new(2, 1, Rgba([10, 20, 30, 255]));
    let png = encode_png(&c);
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(&png[12..16], b"IHDR");
    assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 2);
    assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 1);
    // Bit depth 8, color type 6 (RGBA).
    assert_eq!((png[24], png[25]), (8, 6));
    // The file ends with the standard IEND chunk and its CRC.
    assert_eq!(&png[png.len() - 12..], b"\0\0\0\0IEND\xaeB`\x82");
}

#[test]
fn painting_is_deterministic() {
    let mut a = Canvas::new(20, 10, Rgba([255, 255, 255, 255]));
    let mut b = Canvas::new(20, 10, Rgba([255, 255, 255, 255]));
    let items = vec![
        Item::Fill {
            x: 0.5,
            y: 0.5,
            w: 10.0,
            h: 5.0,
            radius: 2.0,
            color: Rgba([200, 0, 0, 255]),
        },
        Item::Text {
            x: 1.0,
            y: 1.0,
            line_height: 8.0,
            size: 8.0,
            text: "Hi".into(),
            color: Rgba([0, 0, 0, 255]),
        },
    ];
    paint(&mut a, &items);
    paint(&mut b, &items);
    assert_eq!(encode_png(&a), encode_png(&b));
}

#[test]
fn the_display_list_paints_backgrounds_borders_then_text() {
    use weft_layout::layout;
    use weft_style::{Cascade, ScopeId, Tree, module_styles};
    let src = "<weft version=\"1\">\n<component name=\"T\">\n<style>\nsection { background: #102030; border: 2px solid #ff0000; padding: 4px; color: #00ff00; }\n</style>\n</component>\n</weft>\n";
    let m = module_styles(src).unwrap();
    let mut tree = Tree::new();
    let host = tree.element(None, "T", ScopeId::DOCUMENT);
    let scope = tree.new_scope(host);
    let section = tree.element(Some(host), "section", scope);
    let p = tree.element(Some(section), "p", scope);
    tree.text(p, "Hi");
    let mut c = Cascade::new(&tree);
    c.sheet(scope, m.sheet("T").unwrap());
    let styles = c.finish();
    let boxes = layout(&tree, &styles, host, 100.0);
    let list = display_list(&boxes);
    assert!(
        matches!(
            &list[0],
            Item::Fill { x, y, w, color: Rgba([16, 32, 48, 255]), .. } if *x == 0.0 && *y == 0.0 && *w == 100.0
        ),
        "{list:?}"
    );
    assert!(
        matches!(&list[1], Item::Border { color: Rgba([255, 0, 0, 255]), width, .. } if width.inline_start == 2.0),
        "{list:?}"
    );
    assert!(
        matches!(&list[2], Item::Text { text, color: Rgba([0, 255, 0, 255]), x, .. } if text == "Hi" && *x == 6.0),
        "{list:?}"
    );
    assert_eq!(list.len(), 3);
}

#[test]
fn items_scale_to_device_pixels() {
    let mut items = vec![Item::Text {
        x: 1.0,
        y: 2.0,
        line_height: 8.0,
        size: 8.0,
        text: "Hi".into(),
        color: Rgba([0, 0, 0, 255]),
    }];
    scale_items(&mut items, 2.0);
    assert!(matches!(
        &items[0],
        Item::Text { x, y, line_height, size, .. } if (*x, *y, *line_height, *size) == (2.0, 4.0, 16.0, 16.0)
    ));
}
