//! Falling snow for a custom theme's `[background] kind = "snow"`.
//!
//! On a live fence the flakes are GPU-composited sprites: each flake is a `SpriteVisual` with a
//! small premultiplied sprite surface as its brush, and a single hidden clock visual drives every
//! flake's offset/rotation through composition expression animations. The compositor animates
//! and rasterises the whole layer on its own clock at display refresh rate, so the snow stays
//! smooth without redrawing the plate at 60 Hz. Theme colours, counts and speed compile into the
//! layer once; the GPU sprite surfaces are cached per theme colour/device generation and shared
//! between fences. Offscreen draws without a composition host (previews, tests) use the
//! Direct2D sprite path below so the same arrangement can be rendered to an image.
//!
//! The crystals are not bitmaps shipped with the app: each design is a signed-distance shape
//! evaluated once into a small premultiplied BGRA sprite. The designs are irregular dendritic
//! flakes — uneven arm lengths, bent branches, missing twigs and varied buds — so the snowfall
//! reads as natural crystals of many sizes rather than stamped symmetry. The theme's `layer1`
//! colours the near/mid crystals, `layer2` the smaller, dimmer far crystals.

use crate::backdrop::Image;
use crate::bitmaps::BitmapCache;
use crate::comp;
use crate::panel::{ThemeHost, with_theme_host};
use crate::theme::{SnowBackdrop, Theme};
use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::rc::Rc;
use windows_canvas::{
    Bitmap, CanvasCompositionExt, ColorF, DrawingSession, GradientStop, Matrix3x2, Rect,
    RoundedRect, Vector2,
};
use windows_composition::{
    CompositionDrawingSurface, CompositionSurfaceBrush, ContainerVisual, SpriteVisual,
};
use windows_core::{HSTRING, Interface, Result};
use windows_numerics::Vector3;
use windows_time::TimeSpan;

/// Sprite edge in pixels. 128 keeps the largest near flake crisp at 200 % scaling.
const SPRITE_PX: u32 = 128;
const DESIGNS: usize = 8;
/// A drift cycle carries a near flake across the plate this many times at `fall_speed = 1`.
/// With the themes' ~36 s `drift_s` that is a gentle 18 s descent from top to bottom.
const BASE_CYCLES: f32 = 2.0;
/// The GPU clock runs this many theme drift cycles per loop. Every flake's cycle count is
/// rounded to an integer over the whole loop, so the loop restarts without a visible jump while
/// keeping the original speed distribution.
const CLOCK_SCALE: f32 = 30.0;

/// Draw the theme's snow inside `outer`. `plate_a` is the same fade the panel itself uses, so
/// a transparent or hidden fence fades its snow with it. `theme.drift_running` gates the GPU
/// composition clock; without one (direct `RenderTarget` draws) the panel-surface fallback uses
/// the window's shared `theme.drift_phase` ambient clock instead.
pub(crate) fn draw(
    session: &DrawingSession<'_>,
    bitmaps: &mut BitmapCache,
    theme: &Theme,
    outer: Rect,
    plate_a: f32,
    dpi_scale: f32,
) -> Result<()> {
    let snow = theme.snow;
    let width = outer.width();
    let height = outer.height();
    if !snow.is_on() || plate_a <= 0.0 || width <= 1.0 || height <= 1.0 {
        let _ = with_theme_host(|host| hide_layer(&host));
        return Ok(());
    }
    if let Some(result) =
        with_theme_host(|host| draw_composited(&host, theme, outer, plate_a, dpi_scale.max(0.25)))
    {
        match result {
            Ok(()) => return Ok(()),
            Err(error) => {
                tracing::debug!(error = %error, "GPU snow layer failed; drawing it into the panel");
            }
        }
    }
    draw_canvas(session, bitmaps, theme, outer, plate_a)
}

/// Hides the panel's GPU snow layer (plate faded out, window rolled up to nothing).
pub(crate) fn hide() {
    let _ = with_theme_host(|host| hide_layer(&host));
}

/// Removes the panel's GPU snow layer (the theme no longer asks for snow).
pub(crate) fn clear() {
    crate::panel::clear_theme_layer();
}

/// How much of the authored sheen survives over the clear glass plate. The snow theme runs on
/// the Liquid Glass recipe (refraction and rim light come from the GPU lens), so these washes
/// are only a faint icy reflection on top of the desktop showing through — not a painted body.
const GLASS_SHEEN: f32 = 0.38;

/// Paints the clear acrylic-glass sheen behind the snowflakes for `kind = "snow"`: a cool,
/// airy glass pane. Real glass reads transparent and glossy, not painted: soft window-light
/// reflections (broad diagonal bands), a crisp top bevel, a bright lower-edge reflection, a
/// small specular streak and a very light cool corner tint. The theme's panel gradient supplies
/// the translucent tint; these passes add a faint glass sheen on top, under the falling
/// crystals, at `GLASS_SHEEN` so the wallpaper stays clearly visible through the panel.
pub(crate) fn draw_backdrop(
    session: &DrawingSession<'_>,
    theme: &Theme,
    outer: Rect,
    radius: f32,
    plate_a: f32,
) -> Result<()> {
    let snow = theme.snow;
    let (w, h) = (outer.width(), outer.height());
    if !snow.is_on() || plate_a <= 0.0 || w <= 1.0 || h <= 1.0 {
        return Ok(());
    }
    let shape = RoundedRect::uniform(outer, radius);
    let a = |v: f32| (v.clamp(0.0, 1.0) * plate_a * GLASS_SHEEN * 255.0).round() as u8;
    let white = |v: f32| ColorF::from_rgba8(255, 255, 255, a(v));
    let ice = |v: f32| {
        let mut c = snow.far;
        c.a = v.clamp(0.0, 1.0) * plate_a * GLASS_SHEEN;
        c
    };

    // 1. Airy summer-sky wash from the top: very light, slightly cool, so the pane breathes
    //    like clear glass in daylight instead of sitting in a heavy blue body.
    let air = session.create_linear_gradient(
        Vector2::new(outer.left, outer.top),
        Vector2::new(outer.left, outer.top + h * 0.62),
        &[
            GradientStop::new(0.0, white(0.42)),
            GradientStop::new(0.34, white(0.20)),
            GradientStop::new(0.72, white(0.05)),
            GradientStop::new(1.0, ColorF::TRANSPARENT),
        ],
    )?;
    session.fill_rounded_rect(&shape, &air);

    // 2. A soft aqua glow low on the right: the cool summer water tone seen through the pane.
    let aqua = session.create_radial_gradient(
        Vector2::new(outer.left + w * 0.80, outer.top + h * 0.92),
        w * 0.62,
        h * 0.95,
        &[
            GradientStop::new(0.0, ice(0.24)),
            GradientStop::new(0.48, ice(0.10)),
            GradientStop::new(1.0, ColorF::TRANSPARENT),
        ],
    )?;
    session.fill_rounded_rect(&shape, &aqua);

    // 3. Broad window-light reflection: a gentle diagonal band of light falling across the
    //    acrylic the way a window reflects in a clean glass sheet. Soft edges keep it glossy
    //    rather than printed; a second, narrower companion band adds depth.
    let window = session.create_linear_gradient(
        Vector2::new(outer.left + w * 0.06, outer.top - h * 0.04),
        Vector2::new(outer.left + w * 0.60, outer.top + h * 1.04),
        &[
            GradientStop::new(0.00, ColorF::TRANSPARENT),
            GradientStop::new(0.26, ColorF::TRANSPARENT),
            GradientStop::new(0.36, white(0.10)),
            GradientStop::new(0.42, white(0.24)),
            GradientStop::new(0.48, white(0.10)),
            GradientStop::new(0.56, ColorF::TRANSPARENT),
            GradientStop::new(1.00, ColorF::TRANSPARENT),
        ],
    )?;
    session.fill_rounded_rect(&shape, &window);

    let window2 = session.create_linear_gradient(
        Vector2::new(outer.left + w * 0.32, outer.top - h * 0.04),
        Vector2::new(outer.left + w * 0.86, outer.top + h * 1.04),
        &[
            GradientStop::new(0.00, ColorF::TRANSPARENT),
            GradientStop::new(0.34, ColorF::TRANSPARENT),
            GradientStop::new(0.41, white(0.08)),
            GradientStop::new(0.45, white(0.16)),
            GradientStop::new(0.49, white(0.06)),
            GradientStop::new(0.56, ColorF::TRANSPARENT),
            GradientStop::new(1.00, ColorF::TRANSPARENT),
        ],
    )?;
    session.fill_rounded_rect(&shape, &window2);

    // 4. A small crisp specular streak near the upper-left, like the direct sun reflection on
    //    polished acrylic — short and bright, fading into the soft window band.
    let spec_center = Vector2::new(outer.left + w * 0.14, outer.top + h * 0.16);
    let spec = session.create_linear_gradient(
        Vector2::new(spec_center.x - w * 0.04, spec_center.y - h * 0.10),
        Vector2::new(spec_center.x + w * 0.06, spec_center.y + h * 0.10),
        &[
            GradientStop::new(0.0, ColorF::TRANSPARENT),
            GradientStop::new(0.36, white(0.10)),
            GradientStop::new(0.50, white(0.36)),
            GradientStop::new(0.62, white(0.10)),
            GradientStop::new(1.0, ColorF::TRANSPARENT),
        ],
    )?;
    session.fill_rounded_rect(&shape, &spec);

    // 5. Glass bevel: a crisp bright line along the top edge fading inward, a thinner one on
    //    the left, and a frosted rim glow all around — the polished cut edge of an acrylic
    //    sheet, and the single most recognisable glass cue.
    let top_bevel = session.create_linear_gradient(
        Vector2::new(outer.left, outer.top),
        Vector2::new(outer.left, outer.top + h * 0.09),
        &[
            GradientStop::new(0.0, white(0.60)),
            GradientStop::new(0.16, white(0.22)),
            GradientStop::new(0.52, white(0.05)),
            GradientStop::new(1.0, ColorF::TRANSPARENT),
        ],
    )?;
    session.fill_rounded_rect(&shape, &top_bevel);
    let left_bevel = session.create_linear_gradient(
        Vector2::new(outer.left, outer.top),
        Vector2::new(outer.left + w * 0.05, outer.top),
        &[
            GradientStop::new(0.0, white(0.26)),
            GradientStop::new(0.45, white(0.08)),
            GradientStop::new(1.0, ColorF::TRANSPARENT),
        ],
    )?;
    session.fill_rounded_rect(&shape, &left_bevel);

    // 6. Bottom reflection: a thin crisp bright line right above the lower edge plus a soft
    //    glow lifting off it — light caught at the base of a glass pane, the classic glossy cue.
    let low_line = session.create_linear_gradient(
        Vector2::new(outer.left, outer.bottom),
        Vector2::new(outer.left, outer.bottom - h * 0.035),
        &[
            GradientStop::new(0.0, white(0.58)),
            GradientStop::new(0.35, white(0.22)),
            GradientStop::new(1.0, ColorF::TRANSPARENT),
        ],
    )?;
    session.fill_rounded_rect(&shape, &low_line);
    let low_glow = session.create_linear_gradient(
        Vector2::new(outer.left, outer.bottom),
        Vector2::new(outer.left, outer.bottom - h * 0.20),
        &[
            GradientStop::new(0.0, white(0.14)),
            GradientStop::new(0.40, white(0.05)),
            GradientStop::new(1.0, ColorF::TRANSPARENT),
        ],
    )?;
    session.fill_rounded_rect(&shape, &low_glow);

    // 7. Cool corner tint: very light, keeps the pane luminous and pushes the centre forward
    //    without turning the corners muddy.
    let corners = session.create_radial_gradient(
        Vector2::new(outer.left + w * 0.50, outer.top + h * 0.46),
        w * 0.74,
        h * 1.08,
        &[
            GradientStop::new(0.0, ColorF::TRANSPARENT),
            GradientStop::new(0.58, ColorF::TRANSPARENT),
            GradientStop::new(0.84, ice(0.10)),
            GradientStop::new(1.0, ice(0.22)),
        ],
    )?;
    session.fill_rounded_rect(&shape, &corners);
    Ok(())
}

fn hide_layer(host: &ThemeHost<'_>) -> Result<()> {
    if let Some(layer) = host.layer.borrow().as_ref() {
        layer.container.set_visible(false);
    }
    Ok(())
}

// ---------------------------------------------------------------- GPU composition path

#[derive(Clone, Copy, PartialEq, Eq)]
struct LayerKey {
    near: u32,
    far: u32,
    count: u32,
    speed_bits: u32,
    dpi_bits: u32,
}

fn layer_key(snow: SnowBackdrop, dpi_scale: f32) -> LayerKey {
    LayerKey {
        near: color_key(snow.near),
        far: color_key(snow.far),
        count: snow.count as u32,
        speed_bits: snow.speed.to_bits(),
        dpi_bits: dpi_scale.to_bits(),
    }
}

fn draw_composited(
    host: &ThemeHost<'_>,
    theme: &Theme,
    outer: Rect,
    plate_a: f32,
    dpi_scale: f32,
) -> Result<()> {
    if host.snow_failed.get() {
        return Err(windows_core::Error::from_hresult(windows_core::HRESULT(
            0x8013_1509_u32 as i32,
        )));
    }
    let snow = theme.snow;
    let key = layer_key(snow, dpi_scale);
    let mut slot = host.layer.borrow_mut();
    if slot.as_ref().is_some_and(|layer| layer.key != key) {
        // Dropping the old layer removes its visual from the root.
        slot.take();
    }
    if slot.is_none() {
        // Uploading sprite surfaces starts another Direct2D draw, which cannot nest inside the
        // panel's own draw. Queue the layer and let `Panel::draw_ex` build it right after
        // `EndDraw`; the compositor shows it on the next commit, without an app frame.
        *host.pending_snow.borrow_mut() = Some(PendingSnow {
            theme: *theme,
            outer,
            plate_a,
            dpi_scale,
        });
        return Ok(());
    }
    let layer = slot.as_mut().expect("layer was just built");
    layer.update_footprint(particle_factor(outer))?;
    configure_layer(layer, outer, plate_a, dpi_scale);
    layer.sync_clock(host.raw_compositor, theme)
}

/// Queued GPU snow layer request from one panel draw.
pub(crate) struct PendingSnow {
    pub(crate) theme: Theme,
    pub(crate) outer: Rect,
    pub(crate) plate_a: f32,
    pub(crate) dpi_scale: f32,
}

fn particle_factor(outer: Rect) -> f32 {
    (outer.width().min(outer.height()) / 220.0).clamp(0.65, 1.35)
}

fn configure_layer(layer: &SnowLayer, outer: Rect, plate_a: f32, dpi_scale: f32) {
    layer
        .container
        .set_offset(outer.left * dpi_scale, outer.top * dpi_scale, 0.0);
    layer.container.set_size(
        (outer.width() * dpi_scale).max(1.0),
        (outer.height() * dpi_scale).max(1.0),
    );
    layer.container.set_opacity(plate_a.clamp(0.0, 1.0));
    layer.container.set_visible(true);
}

/// Runs after the panel's `EndDraw`, outside any active Direct2D draw, to compile and attach the
/// queued snow layer.
pub(crate) fn flush_pending() {
    let _ = with_theme_host(|host| {
        let Some(pending) = host.pending_snow.borrow_mut().take() else {
            return;
        };
        if host.snow_failed.get() {
            return;
        }
        match SnowLayer::build(&host, &pending.theme, pending.outer, pending.dpi_scale) {
            Ok(layer) => {
                configure_layer(&layer, pending.outer, pending.plate_a, pending.dpi_scale);
                *host.layer.borrow_mut() = Some(layer);
            }
            Err(error) => {
                tracing::debug!(%error, "GPU snow layer build failed; using panel snow");
                host.snow_failed.set(true);
            }
        }
    });
}

/// One fence's GPU snow layer: a container holding the sprite visuals, its clock visual, and the
/// link to the root collection it was inserted into (so dropping the layer removes it).
pub(crate) struct SnowLayer {
    key: LayerKey,
    container: ContainerVisual,
    container_raw: comp::Visual,
    parent: comp::VisualCollection,
    clock_raw: comp::Visual,
    clock_duration_ms: i64,
    clock_running: bool,
    flakes: Vec<FlakeVisual>,
    size_factor: f32,
    dpi_scale: f32,
    _sprites: Rc<ColorSprites>,
}

struct FlakeVisual {
    sprite: SpriteVisual,
    offset: comp::ExpressionAnimation,
    /// Footprint before the plate-size factor and DPI scaling, in DIPs.
    size_dip: f32,
}

impl SnowLayer {
    fn build(host: &ThemeHost<'_>, theme: &Theme, outer: Rect, dpi_scale: f32) -> Result<Self> {
        let snow = theme.snow;
        // Flake expressions read the live container size every frame, so resizes only update the
        // per-flake footprint parameters (see `update_footprint`), never the expression tree.
        let container = host.compositor.create_container_visual();
        container.set_size(1.0, 1.0);

        let clock = host.compositor.create_sprite_visual();
        clock.set_size(1.0, 1.0);
        clock.set_opacity(0.0);
        clock.set_offset(0.0, 0.0, 0.0);
        insert_top(&container, &clock);
        let clock_raw: comp::Visual = clock.as_raw().cast()?;

        // Sprite surfaces are compiled per theme colour and shared across fences/devices of the
        // same generation.
        let near_sprites = if snow.near.a > 0.0 {
            Some(stage(
                "compile near sprites",
                color_sprites(host, snow.near),
            )?)
        } else {
            None
        };
        let far_sprites = if snow.far.a > 0.0 {
            Some(stage("compile far sprites", color_sprites(host, snow.far))?)
        } else {
            None
        };
        let shared = near_sprites
            .clone()
            .or_else(|| far_sprites.clone())
            .expect("snow is on with at least one visible colour");
        let snow_obj: comp::CompositionObject = container.as_raw().cast()?;
        let clock_obj: comp::CompositionObject = clock_raw.cast()?;

        let count = snow.count as u32;
        let near_n = ((count + 3) / 4).max(2);
        let mid_n = (count / 3).max(2);
        let far_n = (count / 2 + count / 8 + 4).max(2);
        // The canvas path scales footprints from the plate's smaller side (DIPs) and then the
        // DPI scale to physical pixels. Expressions use the live container size in pixels; the
        // footprint factor can be updated later on resize without rebuilding expressions.
        let size_factor = particle_factor(outer);
        let footprint_scale = size_factor * dpi_scale;
        let size_px = (outer.width() * dpi_scale, outer.height() * dpi_scale);
        let mut flakes = Vec::new();

        if let Some(sprites) = &far_sprites {
            flakes.extend(emit_layer(
                host,
                &container,
                &snow_obj,
                &clock_obj,
                sprites,
                LayerSpec {
                    seed: 0x1000_0002,
                    count: far_n,
                    color_alpha: snow.far.a,
                    size_min: 2.6,
                    size_max: 12.5,
                    opacity_min: 0.34,
                    opacity_max: 0.70,
                    speed_factor: 0.46,
                    sway_min: 0.012,
                    sway_max: 0.032,
                    rotate: false,
                },
                snow.speed,
                footprint_scale,
                size_px,
            )?);
        }
        if let Some(sprites) = &near_sprites {
            flakes.extend(emit_layer(
                host,
                &container,
                &snow_obj,
                &clock_obj,
                sprites,
                LayerSpec {
                    seed: 0x2000_0001,
                    count: mid_n,
                    color_alpha: snow.near.a,
                    size_min: 8.5,
                    size_max: 23.0,
                    opacity_min: 0.52,
                    opacity_max: 0.82,
                    speed_factor: 0.72,
                    sway_min: 0.020,
                    sway_max: 0.045,
                    rotate: true,
                },
                snow.speed,
                footprint_scale,
                size_px,
            )?);
            flakes.extend(emit_layer(
                host,
                &container,
                &snow_obj,
                &clock_obj,
                sprites,
                LayerSpec {
                    seed: 0x2000_0002,
                    count: near_n,
                    color_alpha: snow.near.a,
                    size_min: 13.0,
                    size_max: 46.0,
                    opacity_min: 0.78,
                    opacity_max: 1.0,
                    speed_factor: 1.0,
                    sway_min: 0.032,
                    sway_max: 0.068,
                    rotate: true,
                },
                snow.speed,
                footprint_scale,
                size_px,
            )?);
        }

        // Place the snow between the chrome panel and the content panels: above the plate
        // surface (so it is not baked into the 12 Hz redraw) and below the content icons.
        let parent = host.visual.parent().ok_or_else(|| {
            windows_core::Error::from_hresult(windows_core::HRESULT(0x8000_4005_u32 as i32))
        })?;
        let parent_raw: comp::ContainerVisual = parent.as_raw().cast()?;
        let collection = stage("parent children", parent_raw.Children())?;
        let container_raw: comp::Visual = container.as_raw().cast()?;
        let panel_raw: comp::Visual = host.visual.as_raw().cast()?;
        stage(
            "insert snow layer",
            collection.InsertAbove(&container_raw, &panel_raw),
        )?;

        let mut layer = SnowLayer {
            key: layer_key(snow, dpi_scale),
            container,
            container_raw,
            parent: collection,
            clock_raw,
            clock_duration_ms: 0,
            clock_running: false,
            flakes,
            size_factor,
            dpi_scale,
            _sprites: shared,
        };
        stage("sync clock", layer.sync_clock(host.raw_compositor, theme))?;
        Ok(layer)
    }

    /// Re-scales all flake sprites/pivot/margin constants when the plate changes size, without
    /// rebuilding the expression animations (the expressions already follow the container size).
    fn update_footprint(&mut self, factor: f32) -> Result<()> {
        if (factor - self.size_factor).abs() < 0.001 {
            return Ok(());
        }
        for flake in &mut self.flakes {
            let px = (flake.size_dip * factor * self.dpi_scale).max(0.1);
            flake.sprite.set_size(px, px);
            flake.sprite.set_center_point(Vector3 {
                x: px * 0.5,
                y: px * 0.5,
                z: 0.0,
            });
            flake
                .offset
                .SetScalarParameter(&HSTRING::from("halfSize"), px * 0.5)?;
            flake
                .offset
                .SetScalarParameter(&HSTRING::from("edgeMargin"), px * 0.65)?;
        }
        self.size_factor = factor;
        Ok(())
    }

    fn sync_clock(&mut self, compositor: &comp::Compositor, theme: &Theme) -> Result<()> {
        let running = theme.drift_running && theme.motion.drift_s > 0.0;
        if !running {
            if self.clock_running {
                self.clock_raw.StopAnimation(&HSTRING::from("Offset"))?;
                self.clock_raw.SetOffset(Vector3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                })?;
                self.clock_running = false;
            }
            return Ok(());
        }
        let duration_ms = ((theme.motion.drift_s as f64 * CLOCK_SCALE as f64) * 1000.0)
            .round()
            .max(1.0) as i64;
        if !self.clock_running || self.clock_duration_ms != duration_ms {
            let animation = compositor.CreateVector3KeyFrameAnimation()?;
            let easing = compositor.CreateLinearEasingFunction()?;
            animation.InsertKeyFrameWithEasingFunction(
                0.0,
                Vector3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                &easing,
            )?;
            animation.InsertKeyFrameWithEasingFunction(
                1.0,
                Vector3 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                },
                &easing,
            )?;
            animation.SetDuration(TimeSpan::from_millis(duration_ms))?;
            animation.SetIterationBehavior(comp::AnimationIterationBehavior::Forever)?;
            self.clock_raw
                .StartAnimation(&HSTRING::from("Offset"), &animation)?;
            self.clock_duration_ms = duration_ms;
            self.clock_running = true;
        }
        Ok(())
    }
}

impl Drop for SnowLayer {
    fn drop(&mut self) {
        let _ = self.parent.Remove(&self.container_raw);
    }
}

fn insert_top(container: &ContainerVisual, visual: &SpriteVisual) {
    let children = container.children();
    children.insert_at_top(visual);
}

/// Per-depth snow particle recipe shared by the GPU and Direct2D paths.
struct LayerSpec {
    seed: u32,
    count: u32,
    color_alpha: f32,
    size_min: f32,
    size_max: f32,
    opacity_min: f32,
    opacity_max: f32,
    speed_factor: f32,
    sway_min: f32,
    sway_max: f32,
    rotate: bool,
}

/// A skewed size pick: many small/medium flakes with a few larger ones, so sizes do not look
/// uniformly stamped across a layer.
fn size_pick(size_min: f32, size_max: f32, unit: f32) -> f32 {
    lerp(size_min, size_max, unit.powf(1.35))
}

#[allow(clippy::too_many_arguments)]
fn emit_layer(
    host: &ThemeHost<'_>,
    container: &ContainerVisual,
    snow_obj: &comp::CompositionObject,
    clock_obj: &comp::CompositionObject,
    sprites: &ColorSprites,
    layer: LayerSpec,
    snow_speed: f32,
    particle_scale: f32,
    size_px: (f32, f32),
) -> Result<Vec<FlakeVisual>> {
    let mut visuals = Vec::with_capacity(layer.count as usize);
    for i in 0..layer.count {
        let x_norm = rnd(layer.seed, i, 1);
        let y_start = rnd(layer.seed, i, 2);
        let speed_jitter = 0.78 + 0.34 * rnd(layer.seed, i, 3);
        let sway_amp = lerp(layer.sway_min, layer.sway_max, rnd(layer.seed, i, 4));
        let sway_cycles = 0.8 + 1.4 * rnd(layer.seed, i, 5);
        let sway_phase = rnd(layer.seed, i, 6) * TAU;
        let alpha = lerp(layer.opacity_min, layer.opacity_max, rnd(layer.seed, i, 8));
        let design = ((rnd(layer.seed, i, 9) * DESIGNS as f32) as usize).min(DESIGNS - 1);
        let rot0 = rnd(layer.seed, i, 11) * TAU;
        let spin = 0.12 + 0.30 * rnd(layer.seed, i, 12);
        let footprint_dip = size_pick(layer.size_min, layer.size_max, rnd(layer.seed, i, 7));
        let brush = &sprites.crystals[design];
        let footprint = footprint_dip * particle_scale;
        let opacity = (alpha * layer.color_alpha).clamp(0.0, 1.0);
        if opacity <= 0.003 || footprint <= 0.2 {
            continue;
        }
        let sprite = host.compositor.create_sprite_visual();
        sprite.set_brush(brush);
        sprite.set_size(footprint, footprint);
        sprite.set_center_point(Vector3 {
            x: footprint * 0.5,
            y: footprint * 0.5,
            z: 0.0,
        });
        sprite.set_opacity(opacity);
        insert_top(container, &sprite);
        let visual: comp::Visual = sprite.as_raw().cast()?;

        let half = footprint * 0.5;
        let margin = footprint * 0.65;
        let x_frac = 0.02 + 0.96 * x_norm;
        let sway_w = TAU * (sway_cycles * CLOCK_SCALE).round();
        let flow = ((snow_speed * layer.speed_factor * speed_jitter * BASE_CYCLES * CLOCK_SCALE)
            .round() as i32)
            .max(1) as f32;
        let rot_deg = rot0.to_degrees();
        let spin_turns = (spin * CLOCK_SCALE).round();
        let spin_deg = spin_turns * 360.0;

        let offset_expr = format!(
            "Vector3({x_frac}*snow.Size.X+{sway_amp}*snow.Size.X*Sin(clock.Offset.X*{sway_w}+{sway_phase})-halfSize, -edgeMargin-halfSize+Mod({y_start}+clock.Offset.X*{flow},1.0)*(snow.Size.Y+2.0*edgeMargin), 0)",
            x_frac = fmt(x_frac),
            sway_amp = fmt(sway_amp),
            sway_w = fmt(sway_w),
            sway_phase = fmt(sway_phase),
            y_start = fmt(y_start),
            flow = fmt(flow),
        );
        let offset = stage(
            "offset expression create",
            host.raw_compositor
                .CreateExpressionAnimationWithExpression(&HSTRING::from(offset_expr)),
        )?;
        stage(
            "offset snow ref",
            offset.SetReferenceParameter(&HSTRING::from("snow"), snow_obj),
        )?;
        stage(
            "offset clock ref",
            offset.SetReferenceParameter(&HSTRING::from("clock"), clock_obj),
        )?;
        stage(
            "offset size params",
            offset
                .SetScalarParameter(&HSTRING::from("halfSize"), half)
                .and_then(|()| offset.SetScalarParameter(&HSTRING::from("edgeMargin"), margin)),
        )?;
        // Set the base value before starting the expression: assigning Offset after
        // StartAnimation would cancel the animation and leave the flake frozen.
        let px = x_frac * size_px.0 + sway_amp * size_px.0 * sway_phase.sin() - half;
        let py = -margin - half + y_start * (size_px.1 + margin * 2.0);
        visual.SetOffset(Vector3 {
            x: px,
            y: py,
            z: 0.0,
        })?;
        stage(
            "offset start animation",
            visual.StartAnimation(&HSTRING::from("Offset"), &offset),
        )?;

        if layer.rotate {
            visual.SetRotationAngleInDegrees(rot_deg)?;
            let rot_expr = format!(
                "{rot_deg}+clock.Offset.X*{spin_deg}",
                rot_deg = fmt(rot_deg),
                spin_deg = fmt(spin_deg)
            );
            let rotation = stage(
                "rotation expression create",
                host.raw_compositor
                    .CreateExpressionAnimationWithExpression(&HSTRING::from(rot_expr)),
            )?;
            stage(
                "rotation clock ref",
                rotation.SetReferenceParameter(&HSTRING::from("clock"), clock_obj),
            )?;
            stage(
                "rotation start animation",
                visual.StartAnimation(&HSTRING::from("RotationAngleInDegrees"), &rotation),
            )?;
        }
        visuals.push(FlakeVisual {
            sprite,
            offset,
            size_dip: footprint_dip,
        });
    }
    Ok(visuals)
}

fn fmt(value: f32) -> String {
    format!("{value:.4}")
}

fn stage<T>(name: &'static str, result: Result<T>) -> Result<T> {
    result.inspect_err(|error| {
        tracing::debug!(stage = name, %error, "snow layer step failed");
    })
}

/// GPU sprite surfaces for one theme colour, shared across fences of a device generation.
struct ColorSprites {
    _surfaces: Vec<CompositionDrawingSurface>,
    crystals: Vec<CompositionSurfaceBrush>,
}

thread_local! {
    static SPRITES: RefCell<SpriteCache> = RefCell::new(SpriteCache {
        generation: u32::MAX,
        entries: HashMap::new(),
    });
}

struct SpriteCache {
    generation: u32,
    entries: HashMap<u32, Rc<ColorSprites>>,
}

fn color_sprites(host: &ThemeHost<'_>, color: ColorF) -> Result<Rc<ColorSprites>> {
    SPRITES.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.generation != host.generation {
            cache.generation = host.generation;
            cache.entries.clear();
        }
        let key = color_key(color);
        if let Some(sprites) = cache.entries.get(&key) {
            return Ok(sprites.clone());
        }
        let mut surfaces = Vec::with_capacity(DESIGNS);
        let mut crystals = Vec::with_capacity(DESIGNS);
        for design in 0..DESIGNS {
            let (surface, brush) = upload_sprite(host, &crystal_sprite(design, color))?;
            surfaces.push(surface);
            crystals.push(brush);
        }
        let sprites = Rc::new(ColorSprites {
            _surfaces: surfaces,
            crystals,
        });
        cache.entries.insert(key, sprites.clone());
        Ok(sprites)
    })
}

fn upload_sprite(
    host: &ThemeHost<'_>,
    image: &Image,
) -> Result<(CompositionDrawingSurface, CompositionSurfaceBrush)> {
    let surface = stage(
        "create sprite surface",
        host.graphics
            .create_drawing_surface(image.width as f32, image.height as f32),
    )?;
    let drawn = stage(
        "draw sprite surface",
        surface.draw(|session| {
            session.clear(ColorF::TRANSPARENT);
            let bitmap = stage(
                "create sprite bitmap",
                session.create_bitmap(&image.bgra, image.width, image.height),
            )?;
            session.draw_bitmap(
                &bitmap,
                &Rect::from_xywh(0.0, 0.0, image.width as f32, image.height as f32),
                1.0,
            );
            Ok(())
        }),
    )?;
    if !drawn {
        return Err(windows_core::Error::from_hresult(windows_core::HRESULT(
            0x8899_000C_u32 as i32,
        )));
    }
    let brush = host.compositor.create_surface_brush(&surface);
    Ok((surface, brush))
}

fn color_key(color: ColorF) -> u32 {
    (to_u8(color.r) as u32)
        | ((to_u8(color.g) as u32) << 8)
        | ((to_u8(color.b) as u32) << 16)
        | ((to_u8(color.a) as u32) << 24)
}

// ---------------------------------------------------------------- Direct2D preview/fallback path

fn draw_canvas(
    session: &DrawingSession<'_>,
    bitmaps: &mut BitmapCache,
    theme: &Theme,
    outer: Rect,
    plate_a: f32,
) -> Result<()> {
    let snow = theme.snow;
    let width = outer.width();
    let height = outer.height();
    if !snow.is_on() || plate_a <= 0.0 || width <= 1.0 || height <= 1.0 {
        return Ok(());
    }
    let phase = theme.drift_phase.rem_euclid(1.0);
    let fall = (phase * snow.speed).rem_euclid(1.0);
    let scale = (width.min(height) / 220.0).clamp(0.65, 1.35);
    let count = snow.count as u32;
    let near_n = ((count + 3) / 4).max(2);
    let mid_n = (count / 3).max(2);
    let far_n = (count / 2 + count / 8 + 4).max(2);

    if snow.far.a > 0.0 {
        let far = crystal_sprites(session, bitmaps, snow.far)?;
        // Far layer: small, dim, slow crystals behind the rest. No bokeh/dust — crystals only.
        draw_layer(
            session,
            &far,
            Layer {
                seed: 0x1000_0002,
                count: far_n,
                color_alpha: snow.far.a,
                size_min: 2.6,
                size_max: 12.5,
                opacity_min: 0.34,
                opacity_max: 0.70,
                speed_factor: 0.46,
                sway_min: 0.012,
                sway_max: 0.032,
                rotate: false,
                fall_phase: fall,
                base_phase: phase,
                outer,
                scale,
                plate_a,
            },
        )?;
    }

    if snow.near.a > 0.0 {
        let near = crystal_sprites(session, bitmaps, snow.near)?;
        // Mid-depth flakes: medium, softer and slower than the foreground crystals.
        draw_layer(
            session,
            &near,
            Layer {
                seed: 0x2000_0001,
                count: mid_n,
                color_alpha: snow.near.a,
                size_min: 8.5,
                size_max: 23.0,
                opacity_min: 0.52,
                opacity_max: 0.82,
                speed_factor: 0.72,
                sway_min: 0.020,
                sway_max: 0.045,
                rotate: true,
                fall_phase: fall,
                base_phase: phase,
                outer,
                scale,
                plate_a,
            },
        )?;
        // Foreground: large, bright, slowly tumbling irregular crystals.
        draw_layer(
            session,
            &near,
            Layer {
                seed: 0x2000_0002,
                count: near_n,
                color_alpha: snow.near.a,
                size_min: 13.0,
                size_max: 46.0,
                opacity_min: 0.78,
                opacity_max: 1.0,
                speed_factor: 1.0,
                sway_min: 0.032,
                sway_max: 0.068,
                rotate: true,
                fall_phase: fall,
                base_phase: phase,
                outer,
                scale,
                plate_a,
            },
        )?;
    }
    Ok(())
}

struct Layer {
    seed: u32,
    count: u32,
    color_alpha: f32,
    size_min: f32,
    size_max: f32,
    opacity_min: f32,
    opacity_max: f32,
    speed_factor: f32,
    sway_min: f32,
    sway_max: f32,
    rotate: bool,
    fall_phase: f32,
    base_phase: f32,
    outer: Rect,
    scale: f32,
    plate_a: f32,
}

#[allow(clippy::too_many_arguments)]
fn draw_layer(session: &DrawingSession<'_>, sprites: &[Bitmap], l: Layer) -> Result<()> {
    let width = l.outer.width();
    let height = l.outer.height();
    for i in 0..l.count {
        let x_norm = rnd(l.seed, i, 1);
        let y_start = rnd(l.seed, i, 2);
        let speed_jitter = 0.78 + 0.34 * rnd(l.seed, i, 3);
        let sway_amp = lerp(l.sway_min, l.sway_max, rnd(l.seed, i, 4));
        let sway_cycles = 0.8 + 1.4 * rnd(l.seed, i, 5);
        let sway_phase = rnd(l.seed, i, 6) * TAU;
        let size = size_pick(l.size_min, l.size_max, rnd(l.seed, i, 7)) * l.scale;
        let alpha = lerp(l.opacity_min, l.opacity_max, rnd(l.seed, i, 8));
        let design = ((rnd(l.seed, i, 9) * DESIGNS as f32) as usize).min(DESIGNS - 1);
        let rot0 = rnd(l.seed, i, 11) * TAU;
        let spin = 0.12 + 0.30 * rnd(l.seed, i, 12);

        let progress =
            (y_start + l.fall_phase * l.speed_factor * speed_jitter * BASE_CYCLES).rem_euclid(1.0);
        let fade = smoothstep(0.0, 0.08, progress) * (1.0 - smoothstep(0.92, 1.0, progress));
        let bitmap = &sprites[design];
        let opacity = (alpha * l.color_alpha * fade * l.plate_a).clamp(0.0, 1.0);
        if opacity <= 0.003 {
            continue;
        }
        let footprint = size;
        let margin = footprint * 0.65;
        let cx = l.outer.left
            + width * (0.02 + 0.96 * x_norm)
            + sway_amp * width * (l.base_phase * TAU * sway_cycles + sway_phase).sin();
        let cy = l.outer.top - margin + progress * (height + margin * 2.0);
        let dest = Rect::from_xywh(
            cx - footprint * 0.5,
            cy - footprint * 0.5,
            footprint,
            footprint,
        );
        if l.rotate {
            let angle = rot0 + l.base_phase * TAU * spin;
            let saved = session.transform();
            session
                .set_transform(&(Matrix3x2::rotation_around(angle, Vector2::new(cx, cy)) * saved));
            session.draw_bitmap(bitmap, &dest, opacity);
            session.set_transform(&saved);
        } else {
            session.draw_bitmap(bitmap, &dest, opacity);
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- sprites

fn crystal_sprites(
    session: &DrawingSession<'_>,
    cache: &mut BitmapCache,
    color: ColorF,
) -> Result<Vec<Bitmap>> {
    let tag = color_tag(color);
    (0..DESIGNS)
        .map(|design| {
            let key = format!("snow:crystal:{design}:{tag}");
            cached_sprite(session, cache, key, || crystal_sprite(design, color))
        })
        .collect()
}

fn cached_sprite(
    session: &DrawingSession<'_>,
    cache: &mut BitmapCache,
    key: String,
    make: impl FnOnce() -> Image,
) -> Result<Bitmap> {
    if let Some(bitmap) = cache.get(&key) {
        return Ok(bitmap);
    }
    let image = make();
    cache.get_or_upload(session, &key, &image)
}

fn color_tag(color: ColorF) -> String {
    format!(
        "{:02X}{:02X}{:02X}",
        to_u8(color.r),
        to_u8(color.g),
        to_u8(color.b)
    )
}

fn to_u8(c: f32) -> u8 {
    (c.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// One crystal design as signed-distance primitives in full 2D coordinates. Each design grows
/// its own uneven arms and branches from a seed, so no two designs (and no two arms within a
/// design) mirror each other: irregular snowflakes instead of stamped six-fold paper-cut stars.
struct Shape {
    segments: Vec<Seg>,
    dots: Vec<(f32, f32, f32)>,
}

#[derive(Clone, Copy)]
struct Seg {
    ax: f32,
    ay: f32,
    bx: f32,
    by: f32,
    r: f32,
}

/// Small deterministic generator for the procedural crystal shapes.
struct Lcg(u32);

impl Lcg {
    fn new(seed: u32) -> Self {
        Self(seed | 1)
    }

    fn unit(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / 16_777_216.0
    }

    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.unit()
    }

    fn chance(&mut self, p: f32) -> bool {
        self.unit() < p
    }
}

fn design_shape(design: usize) -> Shape {
    let style = design % 8;
    let mut rng = Lcg::new(0xA53C_9E17u32 ^ (design as u32 + 1).wrapping_mul(0x9E37_79B1));
    let arm_count = match style {
        2 | 5 => 5,
        6 => 7,
        _ => 6,
    };
    let tilt = rng.range(0.0, TAU);
    let (len_min, len_max) = match style {
        0 => (0.62, 0.93),
        1 => (0.72, 0.95),
        2 => (0.54, 0.80),
        3 => (0.64, 0.90),
        4 => (0.55, 0.90),
        5 => (0.62, 0.84),
        6 => (0.56, 0.95),
        _ => (0.50, 0.76),
    };
    let (main_lo, main_hi) = match style {
        2 => (0.034, 0.050),
        7 => (0.026, 0.040),
        1 => (0.010, 0.015),
        6 => (0.009, 0.013),
        3 => (0.014, 0.019),
        _ => (0.015, 0.022),
    };
    let (branch_pairs, t0, t1) = match style {
        0 => (5, 0.20, 0.84),
        1 => (2, 0.30, 0.72),
        2 => (2, 0.46, 0.72),
        3 => (4, 0.24, 0.82),
        4 => (3, 0.24, 0.78),
        5 => (3, 0.26, 0.80),
        6 => (2, 0.34, 0.76),
        _ => (2, 0.36, 0.74),
    };
    let (bmin, bmax) = match style {
        0 => (0.09, 0.23),
        1 => (0.07, 0.17),
        2 => (0.12, 0.22),
        3 => (0.11, 0.20),
        4 => (0.08, 0.21),
        5 => (0.09, 0.20),
        6 => (0.06, 0.16),
        _ => (0.08, 0.15),
    };
    let (br_lo, br_hi) = match style {
        2 => (0.022, 0.034),
        7 => (0.018, 0.030),
        0 | 3 | 4 | 5 => (0.009, 0.015),
        _ => (0.006, 0.011),
    };
    let branch_angle = match style {
        2 | 7 => 58.0f32,
        1 | 6 => 55.0f32,
        _ => 60.0f32,
    }
    .to_radians();
    let branch_skip = if style == 4 { 0.42 } else { 0.10 };
    let bud_prob = match style {
        3 => 0.90,
        7 => 0.55,
        0 | 4 => 0.42,
        2 => 0.25,
        5 => 0.22,
        1 => 0.14,
        _ => 0.10,
    };
    let tip_prob = match style {
        0 | 2 | 3 | 5 | 7 => 0.68,
        1 => 0.62,
        4 => 0.50,
        _ => 0.45,
    };
    let main_r = rng.range(main_lo, main_hi);
    let branch_r = rng.range(br_lo, br_hi);
    let mut s = Shape {
        segments: Vec::with_capacity(arm_count * 12),
        dots: Vec::with_capacity(arm_count * 4 + 1),
    };

    for k in 0..arm_count {
        // Uneven spacing, arm lengths and missing side twigs keep every arm distinct.
        let base_angle = tilt + TAU * k as f32 / arm_count as f32 + rng.range(-0.09, 0.09);
        let mut len = rng.range(len_min, len_max);
        if style == 5 && k == 0 {
            len = 0.94;
        } else if style == 5 {
            len *= rng.range(0.72, 0.95);
        } else if rng.chance(0.18) {
            len *= rng.range(0.68, 0.86);
        }
        let (ca, sa) = base_angle.sin_cos();
        s.segments.push(Seg {
            ax: 0.0,
            ay: 0.0,
            bx: ca * len,
            by: sa * len,
            r: main_r * rng.range(0.86, 1.14),
        });
        if rng.chance(tip_prob) {
            let tip_r = match style {
                2 | 7 => rng.range(0.020, 0.032),
                0 | 3 | 4 => rng.range(0.016, 0.028),
                _ => rng.range(0.011, 0.020),
            };
            s.dots.push((ca * len, sa * len, tip_r));
        }
        for b in 0..branch_pairs {
            let u = if branch_pairs > 1 {
                b as f32 / (branch_pairs - 1) as f32
            } else {
                0.55
            };
            let t_frac = (lerp(t0, t1, u) + rng.range(-0.035, 0.035)).clamp(0.10, 0.88);
            let t = len * t_frac;
            let blen = lerp(bmax, bmin, u) * len * rng.range(0.72, 1.28);
            let sx = ca * t;
            let sy = sa * t;
            for side in [-1.0f32, 1.0] {
                if rng.chance(branch_skip) {
                    continue;
                }
                let ba = base_angle + side * (branch_angle + rng.range(-0.16, 0.16));
                let (bca, bsa) = ba.sin_cos();
                let bx = sx + bca * blen;
                let by = sy + bsa * blen;
                if bx * bx + by * by > 0.93 * 0.93 {
                    continue;
                }
                s.segments.push(Seg {
                    ax: sx,
                    ay: sy,
                    bx,
                    by,
                    r: branch_r * rng.range(0.78, 1.18),
                });
                if rng.chance(bud_prob) {
                    let bud = match style {
                        3 => rng.range(0.022, 0.036),
                        7 => rng.range(0.015, 0.025),
                        _ => rng.range(0.011, 0.020),
                    };
                    s.dots.push((bx, by, bud));
                }
            }
        }
    }
    // Slightly off-centre core, so the whole crystal reads hand-grown rather than mechanical.
    let center_r = match style {
        1 | 6 => rng.range(0.026, 0.038),
        2 | 7 => rng.range(0.052, 0.072),
        _ => rng.range(0.042, 0.060),
    };
    s.dots
        .push((rng.range(-0.018, 0.018), rng.range(-0.018, 0.018), center_r));
    s
}

fn seg_sd(px: f32, py: f32, s: &Seg) -> f32 {
    let pax = px - s.ax;
    let pay = py - s.ay;
    let bax = s.bx - s.ax;
    let bay = s.by - s.ay;
    let len2 = bax * bax + bay * bay;
    let h = if len2 > f32::EPSILON {
        ((pax * bax + pay * bay) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = pax - bax * h;
    let dy = pay - bay * h;
    (dx * dx + dy * dy).sqrt() - s.r
}

fn shape_sd(shape: &Shape, x: f32, y: f32) -> f32 {
    let mut d = f32::MAX;
    for seg in &shape.segments {
        d = d.min(seg_sd(x, y, seg));
    }
    for &(cx, cy, cr) in &shape.dots {
        let dx = x - cx;
        let dy = y - cy;
        d = d.min((dx * dx + dy * dy).sqrt() - cr);
    }
    d
}

fn crystal_sprite(design: usize, color: ColorF) -> Image {
    let size = SPRITE_PX;
    let shape = &design_shape(design);
    let mut bgra = vec![0u8; (size * size * 4) as usize];
    let cr = color.r.clamp(0.0, 1.0) * 255.0;
    let cg = color.g.clamp(0.0, 1.0) * 255.0;
    let cb = color.b.clamp(0.0, 1.0) * 255.0;
    let half = size as f32 * 0.5;
    let px = 2.0 / size as f32;
    let aa = px * 1.15;
    for py in 0..size {
        for pxx in 0..size {
            let ux = ((pxx as f32 + 0.5) - half) / half;
            let uy = ((py as f32 + 0.5) - half) / half;
            let r = (ux * ux + uy * uy).sqrt();
            if r > 0.985 {
                continue;
            }
            let sd = shape_sd(shape, ux, uy);
            let core = (0.5 - sd / aa).clamp(0.0, 1.0);
            // A faint frost halo around the crystal, cut off before the sprite's edge so no
            // square seams appear between overlapping flakes.
            let halo = if sd > 0.0 {
                let t = (1.0 - sd / 0.060).clamp(0.0, 1.0);
                t * t * 0.11
            } else {
                0.11
            };
            let mut alpha = core + halo * (1.0 - core);
            if r > 0.95 {
                alpha *= (1.0 - (r - 0.95) / 0.035).clamp(0.0, 1.0);
            }
            let alpha = alpha.clamp(0.0, 1.0);
            if alpha <= 0.003 {
                continue;
            }
            let i = ((py * size + pxx) * 4) as usize;
            // Premultiplied BGRA, as `DrawingSession::create_bitmap` expects.
            bgra[i] = (cb * alpha).round() as u8;
            bgra[i + 1] = (cg * alpha).round() as u8;
            bgra[i + 2] = (cr * alpha).round() as u8;
            bgra[i + 3] = (alpha * 255.0).round() as u8;
        }
    }
    Image {
        width: size,
        height: size,
        bgra,
    }
}

// ---------------------------------------------------------------- helpers

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    if (e1 - e0).abs() <= f32::EPSILON {
        return if x >= e1 { 1.0 } else { 0.0 };
    }
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Stable per-flake pseudo-random value in `0..1` (no allocation, no dependency on `rand`).
fn rnd(seed: u32, index: u32, salt: u32) -> f32 {
    let mut x = seed
        .wrapping_add(index.wrapping_mul(0x9E37_79B1))
        .wrapping_add(salt.wrapping_mul(0x85EB_CA6B));
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    (x & 0x00FF_FFFF) as f32 / 16_777_216.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crystals_are_drawn_and_irregular() {
        let white = ColorF::from_rgba8(255, 255, 255, 255);
        for design in 0..DESIGNS {
            let sprite = crystal_sprite(design, white);
            assert_eq!((sprite.width, sprite.height), (SPRITE_PX, SPRITE_PX));
            let opaque = sprite
                .bgra
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] > 200)
                .count();
            assert!(opaque > 150, "design {design} is nearly empty: {opaque}");
            // A regular snowflake mirrors onto itself; the seeded irregular arms/twigs must
            // break left-right symmetry so the flakes read as natural crystals.
            let w = sprite.width;
            let mut mirrored = Vec::with_capacity((w * sprite.height) as usize);
            for y in 0..sprite.height {
                for x in 0..w {
                    mirrored.push(sprite.bgra[((y * w + (w - 1 - x)) * 4 + 3) as usize]);
                }
            }
            let original: Vec<u8> = sprite
                .bgra
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| p[3])
                .collect();
            assert_ne!(original, mirrored, "design {design} is still symmetric");
        }
    }

    #[test]
    fn designs_are_distinct() {
        let white = ColorF::from_rgba8(255, 255, 255, 255);
        let a = crystal_sprite(0, white).bgra;
        for design in 1..DESIGNS {
            assert_ne!(a, crystal_sprite(design, white).bgra, "design {design}");
        }
    }

    #[test]
    fn flakes_are_deterministic_across_calls() {
        assert_eq!(rnd(7, 3, 11), rnd(7, 3, 11));
        assert_ne!(rnd(7, 3, 11), rnd(7, 4, 11));
        for i in 0..64 {
            let v = rnd(99, i, 1);
            assert!((0.0..1.0).contains(&v));
        }
    }
}
