//! A picture over the whole window: `rune-kit`'s preview, which fits, zooms and pans it, over our shade (`lightbox.rs`).

use rune::{El, Image, KeyEvent, SurfaceFit, Tx, col, el, row, text};
use rune_kit::{ImageZoom, Kit, Preview, scrim};

use crate::feedback::loader;
use crate::icons;
use crate::motion::fade;
use crate::values::{PICTURE_H, PICTURE_W, RAD_LG, RAD_SM, SP_1, SP_2};

pub struct Large<'a> {
    pub image: Option<&'a Image>,
    /// What is said in its place while it is not here.
    pub why: String,
    /// It is on its way.
    pub waits: bool,
    pub name: String,
    /// The way to the ones beside it.
    pub turns: Vec<El>,
    pub acts: Vec<El>,
    /// The names of zoom out, fit, zoom in and close.
    pub labels: [String; 4],
}

#[expect(
    clippy::too_many_arguments,
    reason = "what a picture is, and what its keys and its shade do"
)]
pub fn viewer<S: 'static>(
    k: &Kit,
    layer: &mut Vec<El>,
    window: (f32, f32),
    reduced: bool,
    it: Large<'_>,
    zoom: &ImageZoom,
    lens: impl for<'a> Fn(&'a mut S) -> &'a mut ImageZoom + 'static,
    shut: fn(&mut S),
    key: fn(&mut S, &KeyEvent, &mut Tx) -> bool,
) {
    let ready = it.image.filter(|i| i.is_ready());
    let size = ready.and_then(|i| {
        let points = i.size().map(|[w, h]| [w as f32, h as f32]);
        Some((i, i.intrinsic_size().or(points)?))
    });
    let size = size.filter(|(_, [w, h])| *w > 0.0 && *h > 0.0);
    let (drawn, natural) = match size {
        Some((image, natural)) => (el().pixels_fit(image.pixels(), SurfaceFit::Fit), natural),
        None => {
            let why = if it.waits {
                loader(k, &it.why)
            } else {
                text(it.why).font(k.ty.small).color(k.c.text_muted)
            };
            let room = col().radius(RAD_SM).fill(k.c.layer_03);
            let room = room.items_center().justify_center().child(why);
            (room, [PICTURE_W, PICTURE_H])
        }
    };
    let bar = |parts: Vec<El>| {
        let bar = row()
            .gap(SP_1)
            .px(SP_1)
            .items_center()
            .no_window_drag()
            .radius(RAD_LG)
            .fill(k.c.layer_01);
        k.elevate(bar, &k.elevation.floating).children(parts)
    };
    let name = text(it.name.clone()).font(k.ty.small).color(k.c.text_base);
    let name = name.truncate().max_w(PICTURE_W).px(SP_2);
    let before = [name].into_iter().chain(it.turns).collect();
    let [zoom_out, fit, zoom_in, close] = it.labels;
    layer.push(
        scrim("picture-shade", shut)
            .fill(k.c.scrim)
            .transition(fade()),
    );
    layer.push(
        Preview::new(
            lens,
            natural,
            drawn
                .key("picture-large")
                .role("img")
                .label(it.name.clone()),
        )
        .leading(bar(before).key("picture-about"))
        .trailing(bar(it.acts).key("picture-acts"))
        .icons(
            &icons::MAGNIFYING_GLASS_MINUS,
            &icons::MAGNIFYING_GLASS_PLUS,
        )
        .label(it.name)
        .labels(zoom_out, fit, zoom_in, close)
        .on_close(move |s: &mut S, _| shut(s))
        .on_key(key)
        .build(zoom, k, [window.0, window.1], reduced),
    );
}
