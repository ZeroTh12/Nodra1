//! Headless visual check of a custom theme: the real `draw` + `draw_content` paths, rendered
//! to a BMP. No window, no config writes.
//!
//! cargo run -p pecofence-render --example theme_preview -- themes/xuanjin-royal.toml out.bmp
//! Optional third argument: a wallpaper image to preview a Liquid Glass theme over real desktop
//! pixels through the GPU refracting lens instead of the solid fallback.
use pecofence_render::{
    BitmapCache, ColorF, Image, MonitorBackdrop, Rect, Theme, Vector2, WallpaperPosition,
    fence_chrome::{
        Backdrop, ContentDraw, FenceChrome, FenceStyle, ItemCell, TitleDeco, TitleState,
    },
    gpu_glass::GpuGlass,
    liquid_glass,
};
use std::cell::RefCell;
use std::io::Write;
use std::path::Path;
use std::rc::Rc;
use windows_canvas::{FontWeight, GpuDevice, GradientStop, TextFormat};

fn save_bmp(path: &Path, width: u32, height: u32, pixels: &[u8]) -> std::io::Result<()> {
    let mut f = std::fs::File::create(path)?;
    f.write_all(b"BM")?;
    f.write_all(&(54 + pixels.len() as u32).to_le_bytes())?;
    f.write_all(&[0; 4])?;
    f.write_all(&54u32.to_le_bytes())?;
    f.write_all(&40u32.to_le_bytes())?;
    f.write_all(&(width as i32).to_le_bytes())?;
    f.write_all(&(height as i32).to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?;
    f.write_all(&32u16.to_le_bytes())?;
    f.write_all(&[0; 24])?;
    f.write_all(pixels)
}

/// A 40x40 stand-in icon: a gold rounded square with a lighter top band, so the tile behind it
/// is judged with something on it rather than an empty box.
fn fake_icon(seed: u8) -> Image {
    let (w, h) = (40u32, 40u32);
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            // Rounded corners: fade out the four corner pixels.
            let edge = x < 3 || y < 3 || x > w - 4 || y > h - 4;
            if edge && (x < 2 || y < 2 || x > w - 3 || y > h - 3) {
                continue;
            }
            let t = y as f32 / h as f32;
            let base = match seed % 3 {
                0 => (0xE8u8, 0xC8, 0x7E),
                1 => (0xC6, 0xA0, 0x52),
                _ => (0x9C, 0x86, 0x5A),
            };
            let k = 0.75 + 0.25 * (1.0 - t);
            bgra[i] = (base.2 as f32 * k) as u8;
            bgra[i + 1] = (base.1 as f32 * k) as u8;
            bgra[i + 2] = (base.0 as f32 * k) as u8;
            bgra[i + 3] = 235;
        }
    }
    Image {
        width: w,
        height: h,
        bgra,
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let theme_path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "themes/xuanjin-royal.toml".into());
    let dest = std::env::args()
        .nth(2)
        .unwrap_or_else(|| ".cache/xuanjin-preview.bmp".into());
    let wallpaper_path = std::env::args().nth(3);
    let _ole = pecofence_platform::com::OleGuard::init()?;
    let stack = pecofence_render::RenderStack::new()?;
    let _motion = pecofence_render::motion::Motion::new(&stack)?;

    let text = std::fs::read_to_string(&theme_path)?;
    let parsed = pecofence_render::ThemeV2::parse(&text)?;
    let base = if parsed.meta.dark {
        Theme::dark()
    } else {
        Theme::light()
    };
    let mut theme = parsed.apply(base, [0x60, 0xCD, 0xFF]);
    // The state the app would have while this fence holds the foreground, mid-breath and
    // part way through the drift: the fullest the theme ever looks.
    theme.attention = 0.85;
    theme.drift_phase = 0.3;
    theme.drift_running = true;

    let gpu = GpuDevice::new_or_warp()?;
    let (bw, bh) = (760u32, 560u32);
    let (pw, ph) = (620.0f32, 460.0f32);
    let (px0, py0) = (70.0f32, 50.0f32);
    let title_h = theme.title_height;
    let chrome = FenceChrome::new()?;
    let font = TextFormat::new("Microsoft YaHei", 13.0)?;
    let title_font = TextFormat::with_weight("Microsoft YaHei", 13.0, FontWeight(600))?;

    // Real desktop pixels for a Liquid Glass theme: decode the wallpaper, build the monitor
    // backdrop the app would hand the GPU, and let the lens refract it.
    let wallpaper = wallpaper_path.as_deref().map(|path| {
        let decoded = pecofence_platform::wallpaper::decode_scaled(Path::new(path), 2560, 1440)
            .expect("decode wallpaper");
        let image = Image {
            width: decoded.width,
            height: decoded.height,
            bgra: decoded.bgra,
        };
        let backdrop = MonitorBackdrop::build(
            &image,
            WallpaperPosition::Fill,
            0,
            0,
            bw as i32,
            bh as i32,
            [0, 0, 0],
            theme.acrylic_tint(),
            2,
        );
        Rc::new(vec![backdrop])
    });
    if let Some(sources) = &wallpaper {
        let sample = liquid_glass::foreground_sample(
            sources,
            [px0 as i32, py0 as i32, pw as i32, ph as i32],
        );
        theme = theme.over_glass(&sample);
    }
    let glass_material = RefCell::new(GpuGlass::default());

    // ---- the plate (chrome only) -------------------------------------------------------
    let plate = gpu.create_render_target(pw as u32, ph as u32)?;
    plate.draw(|s| {
        let backdrop = match &wallpaper {
            Some(sources) => Backdrop::GpuGlass {
                material: &glass_material,
                wallpaper: sources,
                rect: [px0 as i32, py0 as i32, pw as i32, ph as i32],
                scale: 1.0,
            },
            None => Backdrop::Solid,
        };
        chrome.draw(
            s,
            &mut BitmapCache::new(),
            &theme,
            1.0,
            pw,
            ph,
            backdrop,
            "工作空间",
            None,
            false,
            0.0,
            1.0,
            &[],
            None,
            TitleDeco::default(),
            TitleState {
                title: 1.0,
                ..Default::default()
            },
            FenceStyle::default(),
        )
    })?;
    let plate_px = plate.read_pixels()?;

    // ---- the content (icons on their tiles) --------------------------------------------
    let content_h = ph - title_h;
    let content = gpu.create_render_target(pw as u32, content_h as u32)?;
    content.draw(|s| {
        let mut cache = BitmapCache::new();
        let names = [
            "设计资料",
            "项目文档",
            "图片素材",
            "会议记录",
            "预算表",
            "合同",
        ];
        let icons: Vec<Image> = (0..names.len()).map(|i| fake_icon(i as u8)).collect();
        let mut keys = Vec::new();
        for (i, icon) in icons.iter().enumerate() {
            let key = format!("fake:{i}");
            let key: &'static str = Box::leak(key.into_boxed_str());
            cache.get_or_upload(s, key, icon)?;
            keys.push(key);
        }
        let cells: Vec<ItemCell<'_>> = names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let col = (i % 3) as f32;
                let row = (i / 3) as f32;
                ItemCell {
                    x: 24.0 + col * 190.0,
                    y: 10.0 + row * 116.0,
                    w: 150.0,
                    h: 104.0,
                    icon_key: keys[i],
                    icon: Some(&icons[i]),
                    label: name,
                    // One cell under the pointer, so the hover edge and sheen are visible too.
                    hover: if i == 1 { 1.0 } else { 0.0 },
                    selection: 0.0,
                    pressed: false,
                    focused: false,
                    dimmed: false,
                    failed: false,
                    drop_target: 0.0,
                    alpha: 1.0,
                    icon_alpha: 1.0,
                    full_label: None,
                }
            })
            .collect();
        let draw = ContentDraw {
            items: &cells,
            group_headers: &[],
            // Real default fence icon size (settings.iconSize = 32), so the tile frame is
            // judged at the footprint a user actually gets.
            icon_size: 32.0,
            label_lines: 1,
            line_h: 17.0,
            icon_top: 8.0,
            label_gap: 4.0,
            scrollbar: None,
            empty_text: None,
            drop_highlight: 0.0,
            marquee: None,
            insert_caret: None,
            insert_caret_alpha: 0.0,
            selection_inactive: 0.0,
            items_bottom: f32::INFINITY,
            hover_name: None,
            hover_name_bar: 0.0,
        };
        chrome.draw_content(s, None, &theme, 1.0, &mut cache, pw, content_h, &draw)
    })?;
    let content_px = content.read_pixels()?;

    // ---- compose ----------------------------------------------------------------------
    let canvas = gpu.create_render_target(bw, bh)?;
    canvas.draw(|s| {
        match &wallpaper {
            Some(sources) => {
                let mut cache = BitmapCache::new();
                let image = sources[0].crop_screen_rect(0, 0, bw as i32, bh as i32);
                let bitmap = cache.get_or_upload(s, "preview:wall", &image)?;
                s.draw_bitmap(
                    &bitmap,
                    &Rect::from_xywh(0.0, 0.0, bw as f32, bh as f32),
                    1.0,
                );
            }
            None => {
                // A neutral desktop: dark wallpaper with a shallow vignette, so the plate can be
                // judged against something that is not itself themed.
                let wall = s.create_linear_gradient(
                    Vector2::new(0.0, 0.0),
                    Vector2::new(0.0, bh as f32),
                    &[
                        GradientStop::new(0.0, ColorF::new(0.055, 0.06, 0.075, 1.0)),
                        GradientStop::new(1.0, ColorF::new(0.025, 0.028, 0.035, 1.0)),
                    ],
                )?;
                s.fill_rect(&Rect::from_xywh(0.0, 0.0, bw as f32, bh as f32), &wall);
            }
        }
        s.draw_text(
            &format!("{} — 离线材质预览（真实渲染管线）", parsed.meta.name),
            &title_font,
            &Rect::from_xywh(px0, 14.0, 600.0, 24.0),
            &s.create_solid_brush(ColorF::new(0.78, 0.74, 0.64, 1.0))?,
        );
        s.draw_text(
            &format!(
                "tile={} backdrop={} glow={} rim_active={} grain={:.3} glass={}",
                theme.tile.is_on(),
                theme.backdrop.is_on(),
                theme.panel.glow.is_some(),
                theme.panel.rim_active.is_some(),
                theme.material.noise,
                theme.liquid_glass
            ),
            &font,
            &Rect::from_xywh(px0, bh as f32 - 26.0, 700.0, 20.0),
            &s.create_solid_brush(ColorF::new(0.55, 0.53, 0.49, 1.0))?,
        );
        Ok(())
    })?;
    let mut pixels = canvas.read_pixels()?;

    // One source pixel over one destination pixel; the surfaces are premultiplied-free BGRA
    // from read_pixels, so a straight lerp is the right composite.
    let blend = |dst: &mut [u8], src: &[u8], at: usize| {
        let a = src[3] as f32 / 255.0;
        if a <= 0.0 {
            return;
        }
        for c in 0..3 {
            dst[at + c] = (src[c] as f32 * a + dst[at + c] as f32 * (1.0 - a)).round() as u8;
        }
        dst[at + 3] = 255;
    };
    // Software composite: the plate, then the content layer over it (the app stacks two
    // surfaces; a preview has to blend them by hand).
    for y in 0..ph as u32 {
        for x in 0..pw as u32 {
            let dst = (((y as f32 + py0) as u32 * bw + (x as f32 + px0) as u32) * 4) as usize;
            let src = ((y * pw as u32 + x) * 4) as usize;
            blend(&mut pixels, &plate_px[src..src + 4], dst);
        }
    }
    for y in 0..content_h as u32 {
        for x in 0..pw as u32 {
            let dst =
                (((y as f32 + py0 + title_h) as u32 * bw + (x as f32 + px0) as u32) * 4) as usize;
            let src = ((y * pw as u32 + x) * 4) as usize;
            blend(&mut pixels, &content_px[src..src + 4], dst);
        }
    }
    if let Some(dir) = Path::new(&dest).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    save_bmp(Path::new(&dest), bw, bh, &pixels)?;
    println!("saved {dest}");
    Ok(())
}
