//! A frame's layer boxes for the lightbox: parsed once from `node.get`, then hit-tested in
//! memory (no I/O while the mouse moves).

use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub id: i64,
    pub name: String,
    pub kind: String,
    /// Page coordinates (`absoluteBounds`).
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Layer {
    fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

/// The subtree in paint order (a parent before its children, siblings back to front). A hidden
/// layer takes its whole subtree with it; a node without `absoluteBounds` is skipped.
pub fn parse_layers(root: &Value) -> Vec<Layer> {
    fn walk(v: &Value, out: &mut Vec<Layer>) {
        if v["visible"].as_bool() == Some(false) {
            return;
        }
        let b = &v["absoluteBounds"];
        if let (Some(id), Some(x), Some(y), Some(w), Some(h)) = (v["id"].as_i64(), b["x"].as_f64(), b["y"].as_f64(), b["width"].as_f64(), b["height"].as_f64()) {
            out.push(Layer { id, name: v["name"].as_str().unwrap_or("").to_string(), kind: v["type"].as_str().unwrap_or("").to_string(), x, y, w, h });
        }
        v["children"].as_array().into_iter().flatten().for_each(|c| walk(c, out));
    }
    let mut out = vec![];
    walk(root, &mut out);
    out
}

/// The layer under a page point: the last box in paint order that holds it, which is the deepest
/// layer of the front-most branch.
pub fn hit(layers: &[Layer], x: f64, y: f64) -> Option<usize> {
    layers.iter().rposition(|l| l.contains(x, y))
}

/// A point inside the drawn image (`local`, in the image's own pixels, `shown` its size) to page
/// coordinates, given the frame's absolute origin and size.
pub fn to_page(origin: (f64, f64), frame: (f64, f64), shown: (f64, f64), local: (f64, f64)) -> (f64, f64) {
    if shown.0 <= 0. || shown.1 <= 0. {
        return origin;
    }
    (origin.0 + local.0 * frame.0 / shown.0, origin.1 + local.1 * frame.1 / shown.1)
}

/// A layer's box as fractions (0..1) of the frame's box `root`: left, top, width, height.
pub fn fractions(root: &Layer, l: &Layer) -> (f64, f64, f64, f64) {
    if root.w <= 0. || root.h <= 0. {
        return (0., 0., 0., 0.);
    }
    ((l.x - root.x) / root.w, (l.y - root.y) / root.h, l.w / root.w, l.h / root.h)
}

/// One line of key style facts from a `node.get` of the layer: size, fills, text, font, radius.
pub fn facts(v: &Value) -> String {
    let mut p: Vec<String> = vec![];
    if let (Some(w), Some(h)) = (v["width"].as_f64(), v["height"].as_f64()) {
        p.push(format!("{w}×{h}"));
    }
    let fills: Vec<String> = v["fills"].as_array().into_iter().flatten().map(|f| f["color"].as_str().map_or_else(|| f["type"].as_str().unwrap_or("fill").to_string(), str::to_string)).collect();
    if !fills.is_empty() {
        p.push(format!("fill {}", fills.join(", ")));
    }
    if let Some(t) = v["characters"].as_str() {
        p.push(format!("text \"{}\"", moe_text(t)));
    }
    if let Some(f) = v["fontFamily"].as_str() {
        let size = v["fontSize"].as_f64().map(|s| format!(" {s}px")).unwrap_or_default();
        let weight = v["fontWeight"].as_i64().map(|w| format!(" w{w}")).unwrap_or_default();
        p.push(format!("font {f}{size}{weight}"));
    }
    if let Some(r) = v["cornerRadius"].as_f64().filter(|r| *r > 0.) {
        p.push(format!("radius {r}"));
    }
    p.join("; ")
}

fn moe_text(t: &str) -> String {
    let one: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 80 { format!("{}…", one.chars().take(80).collect::<String>()) } else { one }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn n(id: i64, x: f64, y: f64, w: f64, h: f64, vis: bool, kids: Vec<Value>) -> Value {
        json!({"id": id, "name": format!("n{id}"), "type": "FRAME", "visible": vis, "absoluteBounds": {"x": x, "y": y, "width": w, "height": h}, "children": kids})
    }

    #[test]
    fn parses_a_subtree_in_paint_order_dropping_hidden_branches() {
        let t = n(1, 0., 100., 400., 300., true, vec![n(2, 10., 110., 100., 100., true, vec![n(3, 20., 120., 10., 10., true, vec![])]), n(4, 0., 100., 50., 50., false, vec![n(5, 0., 100., 5., 5., true, vec![])])]);
        let ids: Vec<i64> = parse_layers(&t).iter().map(|l| l.id).collect();
        assert_eq!(ids, [1, 2, 3]);
        assert!(parse_layers(&json!({"id": 9, "name": "x"})).is_empty());
    }

    #[test]
    fn hit_picks_the_deepest_front_most_layer() {
        let t = n(1, 0., 100., 400., 300., true, vec![n(2, 10., 110., 100., 100., true, vec![n(3, 20., 120., 10., 10., true, vec![])]), n(6, 90., 190., 100., 100., true, vec![])]);
        let ls = parse_layers(&t);
        let id = |x, y| hit(&ls, x, y).map(|i| ls[i].id);
        assert_eq!(id(25., 125.), Some(3));
        assert_eq!(id(60., 150.), Some(2));
        assert_eq!(id(95., 195.), Some(6)); // overlap: the later sibling paints on top
        assert_eq!(id(300., 350.), Some(1));
        assert_eq!(id(500., 500.), None);
    }

    #[test]
    fn hidden_layers_are_never_hit() {
        let t = n(1, 0., 0., 100., 100., true, vec![n(2, 0., 0., 50., 50., false, vec![])]);
        let ls = parse_layers(&t);
        assert_eq!(hit(&ls, 10., 10.).map(|i| ls[i].id), Some(1));
    }

    #[test]
    fn maps_the_image_to_page_with_the_frame_origin() {
        // A 1440x900 frame at (0, 4990) drawn 720x450: the middle of the image is the middle of the frame.
        assert_eq!(to_page((0., 4990.), (1440., 900.), (720., 450.), (360., 225.)), (720., 5440.));
        assert_eq!(to_page((-50., 10.), (100., 100.), (200., 200.), (0., 0.)), (-50., 10.));
        assert_eq!(to_page((5., 5.), (100., 100.), (0., 0.), (3., 3.)), (5., 5.));
        let root = Layer { id: 1, name: String::new(), kind: String::new(), x: 0., y: 100., w: 200., h: 100. };
        let l = Layer { x: 50., y: 150., w: 100., h: 50., ..root.clone() };
        assert_eq!(fractions(&root, &l), (0.25, 0.5, 0.5, 0.5));
    }

    #[test]
    fn facts_summarise_size_fill_text_and_font() {
        let v = json!({"width": 29.0, "height": 18.0, "characters": "9:41", "fills": [{"color": "#16181C", "type": "solid"}], "fontFamily": "Figtree", "fontSize": 15.0, "fontWeight": 600});
        assert_eq!(facts(&v), "29×18; fill #16181C; text \"9:41\"; font Figtree 15px w600");
    }
}
