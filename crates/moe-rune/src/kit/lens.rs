//! Draws the lens of `rune-fx` at every [`MARK`] slot. It keeps no clock: with nothing moving in the window it asks for no frame.

use rune::compose::{DeviceKey, EffectCompositor, PaintFrame};
use rune::render::{EffectPhase, EffectSite};
use rune::wgpu::TextureFormat;
use rune_fx::{Fx, FxFrame, FxLayer, FxOptions, FxRenderer, FxSlot, LensParams, Rgb, Shape, rgb};

pub const MARK: u32 = 1;
/// How far past its edge the lens paints its shadow.
pub const BLEED: f32 = 24.0;

/// The plan's starting numbers, to be tuned by eye on the Mac.
fn params(dark: bool, presence: f32) -> LensParams {
    let tint: Rgb = if dark { rgb(0x1c1c1c) } else { rgb(0xffffff) };
    LensParams {
        frost: 0.6,
        veil: 0.35,
        tint,
        bevel: 14.0,
        presence,
        ..Default::default()
    }
}

struct Ready {
    device: DeviceKey,
    format: TextureFormat,
    fx: FxRenderer,
}

#[derive(Default)]
pub struct LensCompositor {
    ready: Option<Ready>,
}

impl EffectCompositor for LensCompositor {
    fn render(&mut self, f: &mut PaintFrame<'_>) {
        let mut at: Vec<u32> = Vec::new();
        let mut layers: Vec<FxLayer> = Vec::new();
        let mut slots: Vec<FxSlot> = Vec::new();
        for s in f.effect_slots().filter(|s| s.mark == MARK && s.scale > 0.0) {
            let [x, y, w, h] = s.rect.map(|v| v / s.scale);
            let radius = s.instance.radii.iter().fold(0.0f32, |a, r| a.max(r.abs())) / s.scale;
            at.push(s.index);
            // The slot's own entrance is its opacity from 0 to 1; used as presence, the glass grows into place instead of fading in.
            layers.push(
                Fx::lens(params(s.data[0] > 0.5, s.opacity)).on(Shape::rounded(x, y, w, h, radius)),
            );
            slots.push(
                FxSlot::default()
                    .scale(s.scale)
                    .clip(s.instance.clip, s.instance.fade),
            );
        }
        if layers.is_empty() {
            f.draw_ui();
            return;
        }
        let (device, queue, format, key) = (f.device, f.queue, f.format, f.device_key());
        if self
            .ready
            .as_ref()
            .is_none_or(|r| r.device != key || r.format != format)
        {
            let fx = FxRenderer::with_pipeline_cache(
                device,
                format,
                FxOptions { dither: true },
                f.pipeline_cache().as_ref(),
            );
            f.note_pipeline_compiled();
            self.ready = Some(Ready {
                device: key,
                format,
                fx,
            });
        }
        let Some(Ready { fx, .. }) = self.ready.as_mut() else {
            return;
        };
        fx.add_format(device, f.ui.layer_format());
        fx.set_srgb_blend(f.srgb_blend());
        let frame = FxFrame {
            viewport: [f.size.0, f.size.1],
            scale: 1.0,
            layers: &layers,
            backdrop: None,
            sources: &[],
        };
        fx.prepare_with_encoder(device, queue, f.encoder, &frame, &slots);
        let clear = f.clear_color();
        f.prepare_ui();
        f.ui.draw_with_backdrop(
            f.encoder,
            f.target,
            clear,
            &mut |phase, site: &EffectSite<'_>| {
                let Ok(layer) = at.binary_search(&site.index) else {
                    return;
                };
                match phase {
                    EffectPhase::Backdrop(encoder) => {
                        if let Some(behind) = site.backdrop {
                            fx.blur_backdrop(device, queue, encoder, behind, layer);
                        }
                    }
                    EffectPhase::Draw(pass) => {
                        fx.draw_layer_in(pass, site.format, site.origin, layer)
                    }
                }
            },
        );
    }

    fn release_gpu(&mut self) {
        self.ready = None;
    }
}
