//! Rasterizing a display list with [`vello_cpu`], inside the host.
//!
//! This serves no WIT interface. A component changes what is on screen by
//! changing its nodes; the host walks the tree it holds into the display list
//! this module draws, so nothing a component can call takes one.
//!
//! The commands are rounded quads, glyph runs, and clip push/pop. Clips are
//! what enforce the compositor's part of the capability model: the runtime
//! emits one for each component's bounds, and the rasterizer discards
//! anything outside it. "Paint" in `docs/design/zenafx-ui.md`.

use vello_cpu::color::{AlphaColor, PremulRgba8, Srgb};
use vello_cpu::kurbo::{
    Affine, BezPath, Cap, Join, Point, Rect as KRect, RoundedRect, RoundedRectRadii, Shape, Stroke,
};
use vello_cpu::peniko::{Extend, Fill, ImageQuality, ImageSampler};
use vello_cpu::{Image, ImageSource, Pixmap, RenderContext, Resources};

use super::text::TextEngine;
use super::types::{
    BorderColors, Color, Command, Corners, DecorationCmd, DecorationUnderline, Edges, FillRule,
    ImageCmd, ImageFit, LineCap, LineJoin, Quad, Rect, Shadow, VectorCmd, VectorPaint,
};

/// A CPU rasterizer sized to one surface.
pub struct Painter {
    ctx: RenderContext,
    resources: Resources,
    pixmap: Pixmap,
    width: u16,
    height: u16,
}

impl Painter {
    pub fn new(width: u16, height: u16) -> Self {
        let (width, height) = (width.max(1), height.max(1));
        Self {
            ctx: RenderContext::new(width, height),
            resources: Resources::new(),
            pixmap: Pixmap::new(width, height),
            width,
            height,
        }
    }

    pub fn size(&self) -> (u16, u16) {
        (self.width, self.height)
    }

    pub fn resize(&mut self, width: u16, height: u16) {
        let (width, height) = (width.max(1), height.max(1));
        if (width, height) == (self.width, self.height) {
            return;
        }
        self.ctx.reset_and_resize(width, height);
        self.pixmap = Pixmap::new(width, height);
        self.width = width;
        self.height = height;
    }

    /// Draw `commands` over `background` and rasterize. The result is
    /// readable through [`Painter::pixels`] until the next call.
    pub fn draw(&mut self, commands: &[Command], background: Color, text: &TextEngine) {
        let _ = self.draw_timed(commands, background, text);
    }

    /// As [`Painter::draw`], returning the rasterization duration in microseconds.
    pub fn draw_timed(&mut self, commands: &[Command], background: Color, text: &TextEngine) -> u64 {
        #[cfg(not(target_arch = "wasm32"))]
        let started = std::time::Instant::now();
        self.ctx.reset();
        self.ctx.set_paint(alpha(background));
        self.ctx.fill_rect(&KRect::new(
            0.0,
            0.0,
            self.width as f64,
            self.height as f64,
        ));

        // A component may leave clips unbalanced; the rasterizer must not be
        // left holding them, so they are counted and popped at the end.
        let mut clips = 0usize;
        for command in commands {
            match command {
                Command::Quad(q) => {
                    self.draw_quad(q);
                }
                Command::Glyphs(g) => {
                    self.draw_glyphs(g.run, g.x, g.y, g.opacity, text);
                }
                Command::PushClip(c) => {
                    self.ctx.push_clip_path(&rounded_path(&c.rect, c.radii));
                    clips += 1;
                }
                Command::PopClip => {
                    if clips > 0 {
                        self.ctx.pop_clip_path();
                        clips -= 1;
                    }
                }
                Command::Vector(v) => {
                    self.draw_vector(v);
                }
                Command::Image(img) => {
                    self.draw_image(img);
                }
                Command::Decoration(d) => {
                    self.draw_decoration(d);
                }
            }
        }
        for _ in 0..clips {
            self.ctx.pop_clip_path();
        }

        self.ctx.set_transform(Affine::IDENTITY);
        self.ctx.flush();
        self.ctx.render(&mut self.pixmap, &mut self.resources);
        #[cfg(not(target_arch = "wasm32"))]
        {
            started.elapsed().as_micros() as u64
        }
        #[cfg(target_arch = "wasm32")]
        {
            0
        }
    }

    fn draw_quad(&mut self, q: &Quad) {
        let opacity = q.opacity.clamp(0.0, 1.0);
        if opacity <= 0.0 {
            return;
        }
        let radii = q.effective_corner_radii();

        // 1. Subtle outer box shadow (painted behind background).
        if let Some(shadow) = q.shadow {
            self.draw_shadow(&q.bounds, radii, shadow, opacity);
        }

        // 2. Background fill.
        if let Some(fill) = q.background {
            let path = rounded_path(&q.bounds, radii);
            self.ctx.set_paint(scale_alpha(fill, opacity));
            self.ctx.fill_path(&path);
        }

        // 3. Borders (uniform fast path or per-side widths/colors).
        let widths = q.effective_border_widths();
        let colors = q.effective_border_colors();
        self.draw_borders(&q.bounds, radii, widths, colors, opacity);

        // 4. External focus ring / outline (painted outside box bounds).
        if let Some(outline) = q.outline
            && outline.width > 0.0
            && outline.color.a > 0.0
        {
            let expand = outline.offset + outline.width / 2.0;
            let outline_rect = expand_rect(&q.bounds, expand);
            let outline_radii = radii.expand_by(expand);
            let path = rounded_path(&outline_rect, outline_radii);
            self.ctx.set_paint(scale_alpha(outline.color, opacity));
            self.ctx.set_stroke(Stroke::new(outline.width as f64));
            self.ctx.stroke_path(&path);
        }
    }

    fn draw_shadow(&mut self, bounds: &Rect, radii: Corners, shadow: Shadow, opacity: f32) {
        if shadow.color.a <= 0.0 {
            return;
        }
        let shadow_rect = Rect {
            x: bounds.x + shadow.offset_x - shadow.spread,
            y: bounds.y + shadow.offset_y - shadow.spread,
            width: (bounds.width + shadow.spread * 2.0).max(0.0),
            height: (bounds.height + shadow.spread * 2.0).max(0.0),
        };
        if shadow_rect.width <= 0.0 || shadow_rect.height <= 0.0 {
            return;
        }
        self.ctx.set_paint(scale_alpha(shadow.color, opacity));
        if shadow.blur > 0.0 {
            let avg_r = (radii.top_left
                + radii.top_right
                + radii.bottom_right
                + radii.bottom_left)
                * 0.25;
            let shadow_radius = if avg_r > 0.0 {
                (avg_r + shadow.spread).max(0.0)
            } else {
                shadow.spread.max(0.0)
            };
            let max_r = shadow_rect.width.min(shadow_rect.height) * 0.5;
            let krect = KRect::new(
                shadow_rect.x as f64,
                shadow_rect.y as f64,
                (shadow_rect.x + shadow_rect.width) as f64,
                (shadow_rect.y + shadow_rect.height) as f64,
            );
            let std_dev = shadow.blur * 0.5;
            self.ctx
                .fill_blurred_rounded_rect(&krect, shadow_radius.min(max_r), std_dev, false);
        } else {
            let shadow_radii = radii.expand_by(shadow.spread);
            let path = rounded_path(&shadow_rect, shadow_radii);
            self.ctx.fill_path(&path);
        }
    }

    fn draw_borders(
        &mut self,
        bounds: &Rect,
        radii: Corners,
        widths: Edges,
        colors: BorderColors,
        opacity: f32,
    ) {
        let has_top = widths.top > 0.0 && colors.top.is_some();
        let has_right = widths.right > 0.0 && colors.right.is_some();
        let has_bottom = widths.bottom > 0.0 && colors.bottom.is_some();
        let has_left = widths.left > 0.0 && colors.left.is_some();
        if !(has_top || has_right || has_bottom || has_left) {
            return;
        }

        // Fast uniform path: all 4 sides same width and color.
        if has_top
            && has_right
            && has_bottom
            && has_left
            && (widths.top - widths.right).abs() < 1e-4
            && (widths.top - widths.bottom).abs() < 1e-4
            && (widths.top - widths.left).abs() < 1e-4
            && colors.top == colors.right
            && colors.top == colors.bottom
            && colors.top == colors.left
        {
            let w = widths.top;
            let color = colors.top.expect("checked above");
            let inset = inset_rect(bounds, w / 2.0);
            let inset_radii = Corners {
                top_left: (radii.top_left - w / 2.0).max(0.0),
                top_right: (radii.top_right - w / 2.0).max(0.0),
                bottom_right: (radii.bottom_right - w / 2.0).max(0.0),
                bottom_left: (radii.bottom_left - w / 2.0).max(0.0),
            };
            let path = rounded_path(&inset, inset_radii);
            self.ctx.set_paint(scale_alpha(color, opacity));
            self.ctx.set_stroke(Stroke::new(w as f64));
            self.ctx.stroke_path(&path);
            return;
        }

        // General per-side path: clip to the exact border ring (outer rounded
        // rect minus inner rounded rect using opposite winding) and paint each
        // active side as a mitered trapezoid.
        let t = if has_top { widths.top.max(0.0) } else { 0.0 };
        let r = if has_right { widths.right.max(0.0) } else { 0.0 };
        let b = if has_bottom { widths.bottom.max(0.0) } else { 0.0 };
        let l = if has_left { widths.left.max(0.0) } else { 0.0 };

        let x0 = bounds.x as f64;
        let y0 = bounds.y as f64;
        let x1 = (bounds.x + bounds.width) as f64;
        let y1 = (bounds.y + bounds.height) as f64;

        let inner_w = (bounds.width - l - r).max(0.0);
        let inner_h = (bounds.height - t - b).max(0.0);
        let inner_rect = Rect {
            x: bounds.x + l,
            y: bounds.y + t,
            width: inner_w,
            height: inner_h,
        };
        let inner_radii = radii.inset_by(Edges {
            top: t,
            right: r,
            bottom: b,
            left: l,
        });

        let mut ring = rounded_path(bounds, radii);
        if inner_w > 0.0 && inner_h > 0.0 {
            let inner_rev = rounded_path(&inner_rect, inner_radii).reverse_subpaths();
            ring.extend(inner_rev.elements().iter().copied());
        }

        let ix0 = (bounds.x + l).min(bounds.x + bounds.width) as f64;
        let iy0 = (bounds.y + t).min(bounds.y + bounds.height) as f64;
        let ix1 = (bounds.x + bounds.width - r).max(bounds.x) as f64;
        let iy1 = (bounds.y + bounds.height - b).max(bounds.y) as f64;

        self.ctx.push_clip_path(&ring);
        if has_top && let Some(c) = colors.top {
            let trap = trapezoid((x0, y0), (x1, y0), (ix1, iy0), (ix0, iy0));
            self.ctx.set_paint(scale_alpha(c, opacity));
            self.ctx.fill_path(&trap);
        }
        if has_right && let Some(c) = colors.right {
            let trap = trapezoid((x1, y0), (x1, y1), (ix1, iy1), (ix1, iy0));
            self.ctx.set_paint(scale_alpha(c, opacity));
            self.ctx.fill_path(&trap);
        }
        if has_bottom && let Some(c) = colors.bottom {
            let trap = trapezoid((x1, y1), (x0, y1), (ix0, iy1), (ix1, iy1));
            self.ctx.set_paint(scale_alpha(c, opacity));
            self.ctx.fill_path(&trap);
        }
        if has_left && let Some(c) = colors.left {
            let trap = trapezoid((x0, y1), (x0, y0), (ix0, iy0), (ix0, iy1));
            self.ctx.set_paint(scale_alpha(c, opacity));
            self.ctx.fill_path(&trap);
        }
        self.ctx.pop_clip_path();
    }

    /// Paint one registered run with its top-left at `(x, y)`.
    ///
    /// The run is painted exactly as it stands: broken at the width the
    /// layout pass settled on, because that is the break `solve` measured and
    /// placed the box for. Re-breaking here at any other width would paint
    /// text that does not match its own bounds.
    fn draw_glyphs(&mut self, run: u32, x: f32, y: f32, opacity: f32, text: &TextEngine) {
        let opacity = opacity.clamp(0.0, 1.0);
        if opacity <= 0.0 {
            return;
        }
        let Some(registered) = text.get(run) else {
            return;
        };
        self.ctx
            .set_transform(Affine::translate((x as f64, y as f64)));

        for line in registered.paint_layout().lines() {
            for item in line.items() {
                let parley::PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                    continue;
                };
                // Each stretch of glyphs is in the colour of the part of the
                // run it came from.
                let part = glyph_run.style().brush;
                let color = scale_alpha(registered.color_of(part), opacity);
                self.ctx.set_paint(color);
                let parley_run = glyph_run.run();
                let font = parley_run.font().clone();
                let size = parley_run.font_size();
                let coords = parley_run.normalized_coords();
                self.ctx
                    .glyph_run(&mut self.resources, &font)
                    .font_size(size)
                    .normalized_coords(coords)
                    .hint(true)
                    .fill_glyphs(glyph_run.positioned_glyphs().map(|g| vello_cpu::Glyph {
                        id: g.id,
                        x: g.x,
                        y: g.y,
                    }));

                // Text decoration (underline / line-through).
                let (underline, strikethrough) = registered.decorations_of(part);
                if underline || strikethrough {
                    let adv = glyph_run.advance();
                    if adv > 0.0 {
                        let metrics = parley_run.metrics();
                        let baseline = glyph_run.baseline();
                        self.ctx.set_paint(color);
                        if underline {
                            let dy = baseline + metrics.underline_offset.abs().max(size * 0.08);
                            let thickness = metrics.underline_size.max(1.0);
                            self.ctx.fill_rect(&KRect::new(
                                glyph_run.offset() as f64,
                                dy as f64,
                                (glyph_run.offset() + adv) as f64,
                                (dy + thickness) as f64,
                            ));
                        }
                        if strikethrough {
                            let dy = baseline
                                - metrics.strikethrough_offset.abs().max(metrics.ascent * 0.35);
                            let thickness = metrics.strikethrough_size.max(1.0);
                            self.ctx.fill_rect(&KRect::new(
                                glyph_run.offset() as f64,
                                dy as f64,
                                (glyph_run.offset() + adv) as f64,
                                (dy + thickness) as f64,
                            ));
                        }
                    }
                }
            }
        }
        self.ctx.set_transform(Affine::IDENTITY);
    }

    fn draw_vector(&mut self, v: &VectorCmd) {
        let opacity = v.opacity.clamp(0.0, 1.0);
        if opacity <= 0.0
            || v.bounds.width <= 0.0
            || v.bounds.height <= 0.0
            || v.view_box.width <= 0.0
            || v.view_box.height <= 0.0
        {
            return;
        }
        let sx = (v.bounds.width / v.view_box.width) as f64;
        let sy = (v.bounds.height / v.view_box.height) as f64;
        let transform = Affine::translate((v.bounds.x as f64, v.bounds.y as f64))
            * Affine::scale_non_uniform(sx, sy)
            * Affine::translate((-v.view_box.x as f64, -v.view_box.y as f64));
        let stroke_scale = ((sx + sy) * 0.5).max(0.001);

        let resolve_paint = |p: VectorPaint| -> AlphaColor<Srgb> {
            match p {
                VectorPaint::CurrentColor(a) => scale_alpha(v.color, opacity * a.clamp(0.0, 1.0)),
                VectorPaint::Solid(c) => scale_alpha(c, opacity),
            }
        };

        self.ctx.set_transform(transform);
        for layer in &v.layers {
            if let Some(fill) = layer.fill {
                self.ctx.set_fill_rule(match layer.fill_rule {
                    FillRule::NonZero => Fill::NonZero,
                    FillRule::EvenOdd => Fill::EvenOdd,
                });
                self.ctx.set_paint(resolve_paint(fill));
                self.ctx.fill_path(&layer.path);
            }
            if let Some(st) = layer.stroke
                && st.width > 0.0
            {
                let cap = match st.line_cap {
                    LineCap::Butt => Cap::Butt,
                    LineCap::Round => Cap::Round,
                    LineCap::Square => Cap::Square,
                };
                let join = match st.line_join {
                    LineJoin::Miter => Join::Miter,
                    LineJoin::Round => Join::Round,
                    LineJoin::Bevel => Join::Bevel,
                };
                let stroke = Stroke::new((st.width as f64) * stroke_scale)
                    .with_caps(cap)
                    .with_join(join);
                self.ctx.set_paint(resolve_paint(st.paint));
                self.ctx.set_stroke(stroke);
                self.ctx.stroke_path(&layer.path);
            }
        }
        self.ctx.set_fill_rule(Fill::NonZero);
        self.ctx.set_transform(Affine::IDENTITY);
    }

    fn draw_image(&mut self, img: &ImageCmd) {
        let opacity = img.opacity.clamp(0.0, 1.0);
        if opacity <= 0.0 || img.bounds.width <= 0.0 || img.bounds.height <= 0.0 {
            return;
        }
        let iw = img.pixmap.width() as f32;
        let ih = img.pixmap.height() as f32;
        if iw <= 0.0 || ih <= 0.0 {
            return;
        }
        let bw = img.bounds.width;
        let bh = img.bounds.height;
        let (sx, sy) = match img.fit {
            ImageFit::Fill => (bw / iw, bh / ih),
            ImageFit::Contain => {
                let s = (bw / iw).min(bh / ih);
                (s, s)
            }
            ImageFit::Cover => {
                let s = (bw / iw).max(bh / ih);
                (s, s)
            }
            ImageFit::None => (1.0, 1.0),
        };
        let dw = iw * sx;
        let dh = ih * sy;
        let dx = img.bounds.x + (bw - dw) * 0.5;
        let dy = img.bounds.y + (bh - dh) * 0.5;

        let radii = img
            .corner_radii
            .unwrap_or_else(|| Corners::all(img.corner_radius));
        let clip_path = rounded_path(&img.bounds, radii);
        self.ctx.push_clip_path(&clip_path);
        self.ctx.set_transform(Affine::IDENTITY);
        self.ctx.set_paint_transform(
            Affine::translate((dx as f64, dy as f64))
                * Affine::scale_non_uniform(sx as f64, sy as f64),
        );
        self.ctx.set_paint(Image {
            image: ImageSource::Pixmap(img.pixmap.clone()),
            sampler: ImageSampler {
                x_extend: Extend::Pad,
                y_extend: Extend::Pad,
                quality: ImageQuality::Medium,
                alpha: opacity,
            },
        });
        self.ctx.fill_rect(&KRect::new(
            dx as f64,
            dy as f64,
            (dx + dw) as f64,
            (dy + dh) as f64,
        ));
        self.ctx.set_paint_transform(Affine::IDENTITY);
        self.ctx.pop_clip_path();
    }

    fn draw_decoration(&mut self, d: &DecorationCmd) {
        let opacity = d.opacity.clamp(0.0, 1.0);
        if opacity <= 0.0 || d.bounds.width <= 0.0 || d.bounds.height <= 0.0 {
            return;
        }
        let radii = Corners::all(d.corner_radius.max(0.0));
        if let Some(bg) = d.background {
            let path = rounded_path(&d.bounds, radii);
            self.ctx.set_paint(scale_alpha(bg, opacity));
            self.ctx.fill_path(&path);
        }
        if let Some(bc) = d.border_color
            && d.border_width > 0.0
        {
            let inset = inset_rect(&d.bounds, d.border_width * 0.5);
            let inner_radii = Corners {
                top_left: (radii.top_left - d.border_width * 0.5).max(0.0),
                top_right: (radii.top_right - d.border_width * 0.5).max(0.0),
                bottom_right: (radii.bottom_right - d.border_width * 0.5).max(0.0),
                bottom_left: (radii.bottom_left - d.border_width * 0.5).max(0.0),
            };
            let path = rounded_path(&inset, inner_radii);
            self.ctx.set_paint(scale_alpha(bc, opacity));
            self.ctx.set_stroke(Stroke::new(d.border_width as f64));
            self.ctx.stroke_path(&path);
        }
        if d.underline_style != DecorationUnderline::None {
            let color = d
                .underline_color
                .or(d.border_color)
                .unwrap_or(Color::rgb(0.9, 0.2, 0.2));
            let x0 = d.bounds.x as f64;
            let x1 = (d.bounds.x + d.bounds.width) as f64;
            let y = (d.bounds.y + d.bounds.height - 1.5) as f64;
            self.ctx.set_paint(scale_alpha(color, opacity));
            match d.underline_style {
                DecorationUnderline::None => {}
                DecorationUnderline::Solid => {
                    self.ctx.fill_rect(&KRect::new(x0, y, x1, y + 1.5));
                }
                DecorationUnderline::Dashed => {
                    let mut p = BezPath::new();
                    p.move_to(Point::new(x0, y));
                    p.line_to(Point::new(x1, y));
                    self.ctx
                        .set_stroke(Stroke::new(1.5).with_dashes(0.0, [4.0, 3.0]));
                    self.ctx.stroke_path(&p);
                }
                DecorationUnderline::Wavy => {
                    let mut p = BezPath::new();
                    let step = 3.0;
                    let amp = 1.5;
                    p.move_to(Point::new(x0, y));
                    let mut x = x0;
                    let mut up = true;
                    while x < x1 {
                        let nx = (x + step).min(x1);
                        let mid = (x + nx) * 0.5;
                        let cy = if up { y - amp } else { y + amp };
                        p.quad_to(Point::new(mid, cy), Point::new(nx, y));
                        x = nx;
                        up = !up;
                    }
                    self.ctx
                        .set_stroke(Stroke::new(1.3).with_caps(Cap::Round).with_join(Join::Round));
                    self.ctx.stroke_path(&p);
                }
            }
        }
    }

    /// The rasterized frame, premultiplied sRGB, row-major.
    pub fn pixels(&self) -> &[PremulRgba8] {
        self.pixmap.data()
    }

    /// Copy the frame into a `softbuffer` buffer, which wants `0RGB` in a
    /// `u32` per pixel.
    pub fn blit_to(&self, out: &mut [u32]) {
        for (dst, src) in out.iter_mut().zip(self.pixels()) {
            *dst = ((src.r as u32) << 16) | ((src.g as u32) << 8) | src.b as u32;
        }
    }

    /// Copy the frame into an unpremultiplied `RGBA8` byte buffer (`width * height * 4`),
    /// suitable for HTML5 `<canvas>` `ImageData`.
    pub fn blit_rgba_unpremul(&self, out: &mut [u8]) {
        for (dst, src) in out.chunks_exact_mut(4).zip(self.pixels()) {
            let a = src.a;
            if a == 255 {
                dst[0] = src.r;
                dst[1] = src.g;
                dst[2] = src.b;
                dst[3] = 255;
            } else if a == 0 {
                dst[0] = 0;
                dst[1] = 0;
                dst[2] = 0;
                dst[3] = 0;
            } else {
                let a32 = a as u32;
                dst[0] = (((src.r as u32) * 255 + a32 / 2) / a32).min(255) as u8;
                dst[1] = (((src.g as u32) * 255 + a32 / 2) / a32).min(255) as u8;
                dst[2] = (((src.b as u32) * 255 + a32 / 2) / a32).min(255) as u8;
                dst[3] = a;
            }
        }
    }

    /// Raw premultiplied `RGBA8` bytes of the rasterized frame, suitable for
    /// zero-copy upload to a WebGPU `rgba8unorm` texture with
    /// `alphaMode: "premultiplied"`.
    pub fn pixels_rgba_bytes(&self) -> &[u8] {
        self.pixmap.data_as_u8_slice()
    }
}

fn alpha(c: Color) -> AlphaColor<Srgb> {
    AlphaColor::new([c.r, c.g, c.b, c.a])
}

fn scale_alpha(c: Color, opacity: f32) -> AlphaColor<Srgb> {
    AlphaColor::new([c.r, c.g, c.b, (c.a * opacity).clamp(0.0, 1.0)])
}

fn inset_rect(r: &Rect, by: f32) -> Rect {
    Rect {
        x: r.x + by,
        y: r.y + by,
        width: (r.width - by * 2.0).max(0.0),
        height: (r.height - by * 2.0).max(0.0),
    }
}

fn expand_rect(r: &Rect, by: f32) -> Rect {
    Rect {
        x: r.x - by,
        y: r.y - by,
        width: (r.width + by * 2.0).max(0.0),
        height: (r.height + by * 2.0).max(0.0),
    }
}

fn clamped_radii(w: f32, h: f32, radii: Corners) -> RoundedRectRadii {
    let tl = radii.top_left.max(0.0);
    let tr = radii.top_right.max(0.0);
    let br = radii.bottom_right.max(0.0);
    let bl = radii.bottom_left.max(0.0);
    let mut f = 1.0_f32;
    if tl + tr > 0.0 {
        f = f.min(w / (tl + tr));
    }
    if bl + br > 0.0 {
        f = f.min(w / (bl + br));
    }
    if tl + bl > 0.0 {
        f = f.min(h / (tl + bl));
    }
    if tr + br > 0.0 {
        f = f.min(h / (tr + br));
    }
    f = f.clamp(0.0, 1.0);
    RoundedRectRadii::new(
        (tl * f) as f64,
        (tr * f) as f64,
        (br * f) as f64,
        (bl * f) as f64,
    )
}

fn rounded_path(r: &Rect, radii: Corners) -> BezPath {
    let (x0, y0) = (r.x as f64, r.y as f64);
    let (x1, y1) = (x0 + r.width as f64, y0 + r.height as f64);
    if !radii.is_zero() && r.width > 0.0 && r.height > 0.0 {
        RoundedRect::from_rect(
            KRect::new(x0, y0, x1, y1),
            clamped_radii(r.width, r.height, radii),
        )
        .to_path(0.1)
    } else {
        KRect::new(x0, y0, x1, y1).to_path(0.1)
    }
}

fn trapezoid(p0: (f64, f64), p1: (f64, f64), p2: (f64, f64), p3: (f64, f64)) -> BezPath {
    let mut path = BezPath::new();
    path.move_to(Point::new(p0.0, p0.1));
    path.line_to(Point::new(p1.0, p1.1));
    path.line_to(Point::new(p2.0, p2.1));
    path.line_to(Point::new(p3.0, p3.1));
    path.close_path();
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ClipRect, Glyphs, Quad, TextStyle};

    const WHITE: Color = Color::rgb(1.0, 1.0, 1.0);

    fn at(p: &Painter, x: u16, y: u16) -> PremulRgba8 {
        p.pixels()[y as usize * p.size().0 as usize + x as usize]
    }

    fn quad(bounds: Rect, background: Color) -> Command {
        Command::Quad(Quad::plain(bounds, background))
    }

    #[test]
    fn an_empty_display_list_leaves_the_background() {
        let text = TextEngine::new();
        let mut p = Painter::new(8, 8);
        p.draw(&[], Color::rgb(1.0, 0.0, 0.0), &text);
        let px = at(&p, 4, 4);
        assert_eq!((px.r, px.g, px.b), (255, 0, 0));
    }

    #[test]
    fn a_quad_fills_its_bounds_and_nothing_outside_them() {
        let mut text = TextEngine::new();
        let mut p = Painter::new(20, 20);
        p.draw(
            &[quad(
                Rect {
                    x: 5.0,
                    y: 5.0,
                    width: 10.0,
                    height: 10.0,
                },
                Color::rgb(0.0, 0.0, 1.0),
            )],
            WHITE,
            &mut text,
        );
        let inside = at(&p, 10, 10);
        assert_eq!((inside.r, inside.g, inside.b), (0, 0, 255));
        let outside = at(&p, 1, 1);
        assert_eq!((outside.r, outside.g, outside.b), (255, 255, 255));
    }

    #[test]
    fn a_clip_discards_what_falls_outside_it() {
        let mut text = TextEngine::new();
        let mut p = Painter::new(20, 20);
        let blue = Color::rgb(0.0, 0.0, 1.0);
        // The quad covers the whole surface; the clip admits only its
        // top-left quadrant.
        p.draw(
            &[
                Command::PushClip(ClipRect::rect(Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 10.0,
                    height: 10.0,
                })),
                quad(
                    Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 20.0,
                        height: 20.0,
                    },
                    blue,
                ),
                Command::PopClip,
            ],
            WHITE,
            &mut text,
        );
        let clipped_in = at(&p, 5, 5);
        assert_eq!((clipped_in.r, clipped_in.g, clipped_in.b), (0, 0, 255));
        let clipped_out = at(&p, 15, 15);
        assert_eq!((clipped_out.r, clipped_out.g, clipped_out.b), (255, 255, 255));
    }

    /// A component that pushes a clip and never pops it must not leave the
    /// rasterizer holding it.
    #[test]
    fn an_unbalanced_clip_does_not_carry_into_the_next_frame() {
        let mut text = TextEngine::new();
        let mut p = Painter::new(20, 20);
        let full = Rect {
            x: 0.0,
            y: 0.0,
            width: 20.0,
            height: 20.0,
        };
        p.draw(
            &[Command::PushClip(ClipRect::rect(Rect {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0,
            }))],
            WHITE,
            &mut text,
        );
        p.draw(&[quad(full, Color::rgb(0.0, 1.0, 0.0))], WHITE, &text);
        let px = at(&p, 15, 15);
        assert_eq!((px.r, px.g, px.b), (0, 255, 0));
    }

    /// A stray `PopClip` must not underflow into popping a clip the runtime
    /// pushed for someone else.
    #[test]
    fn a_stray_pop_is_ignored() {
        let mut text = TextEngine::new();
        let mut p = Painter::new(20, 20);
        p.draw(
            &[
                Command::PopClip,
                Command::PushClip(ClipRect::rect(Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 10.0,
                    height: 10.0,
                })),
                quad(
                    Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 20.0,
                        height: 20.0,
                    },
                    Color::rgb(0.0, 0.0, 1.0),
                ),
            ],
            WHITE,
            &mut text,
        );
        let outside = at(&p, 15, 15);
        assert_eq!(
            (outside.r, outside.g, outside.b),
            (255, 255, 255),
            "the push should still have clipped"
        );
    }

    #[test]
    fn a_glyph_run_puts_dark_pixels_inside_its_box() {
        let mut text = TextEngine::new();
        let style = TextStyle {
            size: 40.0,
            ..TextStyle::default()
        };
        let run = text.register_run("HHHH", &style);
        let m = text.measure_run(run, None);
        let mut p = Painter::new(m.width.ceil() as u16 + 4, m.height.ceil() as u16 + 4);
        p.draw(
            &[Command::Glyphs(Glyphs {
                run,
                x: 2.0,
                y: 2.0,
                opacity: 1.0,
            })],
            WHITE,
            &mut text,
        );
        let dark = p.pixels().iter().filter(|px| px.r < 128).count();
        assert!(dark > 20, "expected glyph coverage, got {dark} dark pixels");
    }

    /// The painter must draw the break the layout pass settled on. It used to
    /// re-break every run unconstrained, which painted one long line inside a
    /// box that had been sized and placed for a wrapped one — invisible in
    /// the hello demo, whose label never wraps.
    #[test]
    fn a_wrapped_run_paints_wrapped() {
        let mut text = TextEngine::new();
        let style = TextStyle {
            size: 20.0,
            ..TextStyle::default()
        };
        let run = text.register_run("The quick brown fox jumps over the lazy dog", &style);

        // One line, then the width the solve would have settled on.
        let one_line = text.measure_run(run, None);
        let wrapped = text.measure_run(run, Some(one_line.width / 4.0));
        assert!(
            wrapped.height > one_line.height * 1.5,
            "the fixture must actually wrap: {one_line:?} vs {wrapped:?}"
        );

        let mut p = Painter::new(
            wrapped.width.ceil() as u16,
            wrapped.height.ceil() as u16,
        );
        p.draw(
            &[Command::Glyphs(Glyphs {
                run,
                x: 0.0,
                y: 0.0,
                opacity: 1.0,
            })],
            WHITE,
            &text,
        );

        // Ink below the first line can only come from the wrapped break.
        let width = p.size().0 as usize;
        let first_line_rows = one_line.height.ceil() as usize;
        let below = p.pixels()[first_line_rows * width..]
            .iter()
            .filter(|px| px.r < 128)
            .count();
        assert!(
            below > 10,
            "expected ink on later lines, got {below} dark pixels below row {first_line_rows}"
        );
    }

    /// A run of two parts is painted in two colours: each part's glyphs in
    /// the part's own.
    #[test]
    fn each_part_of_a_run_is_painted_in_its_own_colour() {
        let mut text = TextEngine::new();
        let in_colour = |color| TextStyle {
            size: 40.0,
            color,
            ..TextStyle::default()
        };
        let (red, blue) = (
            in_colour(Color::rgb(1.0, 0.0, 0.0)),
            in_colour(Color::rgb(0.0, 0.0, 1.0)),
        );
        let run = text.register_parts(
            &[("HHHH", &red), ("HHHH", &blue)],
            &crate::types::Flow::default(),
        );
        let m = text.measure_run(run, None);
        let mut p = Painter::new(m.width.ceil() as u16 + 4, m.height.ceil() as u16 + 4);
        p.draw(
            &[Command::Glyphs(Glyphs {
                run,
                x: 2.0,
                y: 2.0,
                opacity: 1.0,
            })],
            WHITE,
            &mut text,
        );

        let width = p.size().0 as usize;
        let reddish = |px: &PremulRgba8| px.r > 200 && px.g < 80 && px.b < 80;
        let bluish = |px: &PremulRgba8| px.b > 200 && px.g < 80 && px.r < 80;
        let (mut left, mut right) = ((0, 0), (0, 0));
        for (index, px) in p.pixels().iter().enumerate() {
            let side = if index % width < width / 2 {
                &mut left
            } else {
                &mut right
            };
            side.0 += reddish(px) as u32;
            side.1 += bluish(px) as u32;
        }
        assert!(
            left.0 > 20 && left.1 == 0,
            "the first part is red: {left:?}"
        );
        assert!(
            right.1 > 20 && right.0 == 0,
            "the second is blue: {right:?}"
        );
    }

    #[test]
    fn blit_packs_pixels_as_0rgb() {
        let text = TextEngine::new();
        let mut p = Painter::new(2, 2);
        p.draw(&[], Color::rgb(1.0, 0.0, 0.0), &text);
        let mut buf = [0u32; 4];
        p.blit_to(&mut buf);
        assert_eq!(buf, [0x00FF_0000; 4]);
    }

    #[test]
    fn opacity_blends_quad_over_background() {
        let text = TextEngine::new();
        let mut p = Painter::new(20, 20);
        p.draw(
            &[Command::Quad(Quad {
                opacity: 0.5,
                ..Quad::plain(
                    Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 20.0,
                        height: 20.0,
                    },
                    Color::rgb(0.0, 0.0, 0.0),
                )
            })],
            WHITE,
            &text,
        );
        let mid = at(&p, 10, 10);
        assert!(mid.r > 100 && mid.r < 160, "expected ~50% gray, got {mid:?}");
    }

    #[test]
    fn per_side_borders_and_external_outline_and_shadow_and_rounded_clip() {
        let text = TextEngine::new();
        let mut p = Painter::new(60, 60);
        let q = Quad {
            bounds: Rect {
                x: 15.0,
                y: 15.0,
                width: 30.0,
                height: 30.0,
            },
            background: Some(WHITE),
            border_color: None,
            border_colors: Some(BorderColors {
                top: Some(Color::rgb(1.0, 0.0, 0.0)),
                right: None,
                bottom: Some(Color::rgb(0.0, 0.0, 1.0)),
                left: None,
            }),
            border_width: 0.0,
            border_widths: Some(Edges {
                top: 4.0,
                right: 0.0,
                bottom: 4.0,
                left: 0.0,
            }),
            corner_radius: 0.0,
            corner_radii: None,
            opacity: 1.0,
            shadow: Some(Shadow {
                offset_x: 0.0,
                offset_y: 6.0,
                blur: 4.0,
                spread: 0.0,
                color: Color::rgba(0.0, 0.0, 0.0, 0.5),
            }),
            outline: Some(crate::types::Outline {
                width: 2.0,
                color: Color::rgb(0.0, 1.0, 0.0),
                offset: 2.0,
            }),
        };
        p.draw(&[Command::Quad(q)], WHITE, &text);
        // Top border is red.
        let top_px = at(&p, 30, 16);
        assert!(top_px.r > 200 && top_px.g < 40 && top_px.b < 40, "top {top_px:?}");
        // Bottom border is blue.
        let bot_px = at(&p, 30, 43);
        assert!(bot_px.b > 200 && bot_px.r < 40 && bot_px.g < 40, "bottom {bot_px:?}");
        // Outline sits outside top edge at y = 15 - 2 - 1 = 12.
        let out_px = at(&p, 30, 12);
        assert!(out_px.g > 180 && out_px.r < 80, "outline {out_px:?}");
        // Shadow darkens pixels below the box (around y = 51).
        let sh_px = at(&p, 30, 51);
        assert!(sh_px.r < 250, "shadow {sh_px:?}");

        // Rounded clip leaves corner pixel untouched.
        let mut p2 = Painter::new(40, 40);
        p2.draw(
            &[
                Command::PushClip(ClipRect {
                    rect: Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 40.0,
                        height: 40.0,
                    },
                    radii: Corners::all(16.0),
                }),
                quad(
                    Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 40.0,
                        height: 40.0,
                    },
                    Color::rgb(0.0, 0.0, 1.0),
                ),
                Command::PopClip,
            ],
            WHITE,
            &text,
        );
        let corner = at(&p2, 1, 1);
        assert_eq!((corner.r, corner.g, corner.b), (255, 255, 255), "rounded clip corner");
        let center = at(&p2, 20, 20);
        assert_eq!((center.r, center.g, center.b), (0, 0, 255), "rounded clip center");
    }

    #[test]
    fn vector_image_and_wavy_decoration_rasterize() {
        let text = TextEngine::new();
        let mut p = Painter::new(60, 40);
        let tri = BezPath::from_svg("M 2 2 L 22 12 L 2 22 Z").unwrap();
        let vec_cmd = Command::Vector(VectorCmd {
            bounds: Rect {
                x: 0.0,
                y: 0.0,
                width: 24.0,
                height: 24.0,
            },
            view_box: Rect {
                x: 0.0,
                y: 0.0,
                width: 24.0,
                height: 24.0,
            },
            color: Color::rgb(0.9, 0.1, 0.1),
            opacity: 1.0,
            layers: vec![crate::types::PaintedVectorLayer {
                path: std::sync::Arc::new(tri),
                fill: Some(VectorPaint::CurrentColor(1.0)),
                stroke: None,
                fill_rule: FillRule::NonZero,
            }],
        });

        // 2x2 blue bitmap image.
        let blue_px = PremulRgba8 {
            r: 0,
            g: 0,
            b: 255,
            a: 255,
        };
        let pix = std::sync::Arc::new(Pixmap::from_parts(vec![blue_px; 4], 2, 2));
        let img_cmd = Command::Image(ImageCmd {
            image: 1,
            pixmap: pix,
            bounds: Rect {
                x: 30.0,
                y: 4.0,
                width: 20.0,
                height: 20.0,
            },
            fit: ImageFit::Fill,
            opacity: 1.0,
            corner_radius: 0.0,
            corner_radii: None,
        });

        let wavy_cmd = Command::Decoration(DecorationCmd {
            bounds: Rect {
                x: 2.0,
                y: 28.0,
                width: 40.0,
                height: 10.0,
            },
            background: None,
            border_color: None,
            border_width: 0.0,
            corner_radius: 0.0,
            underline_style: DecorationUnderline::Wavy,
            underline_color: Some(Color::rgb(0.0, 0.7, 0.0)),
            opacity: 1.0,
        });

        p.draw(&[vec_cmd, img_cmd, wavy_cmd], WHITE, &text);
        let tri_px = at(&p, 8, 12);
        assert!(tri_px.r > 200 && tri_px.g < 40 && tri_px.b < 40, "vector fill {tri_px:?}");
        let bmp_px = at(&p, 40, 14);
        assert!(bmp_px.b > 200 && bmp_px.r < 40, "image fill {bmp_px:?}");
        // Wavy green pixels appear near y = 36.
        let has_wavy_green = (4..38).any(|x| {
            (34..=38).any(|y| {
                let c = at(&p, x, y);
                c.g > 120 && c.r < 120
            })
        });
        assert!(has_wavy_green, "expected green wavy underline");
    }

    #[test]
    fn non_square_contain_image_does_not_smear_letterbox() {
        let text = TextEngine::new();
        let mut p = Painter::new(40, 40);
        // 4x1 wide red strip contained inside a 40x40 box -> spans y=15..25; y<14 and y>26 stay white.
        let red_px = PremulRgba8 {
            r: 220,
            g: 20,
            b: 20,
            a: 255,
        };
        let pix = std::sync::Arc::new(Pixmap::from_parts(vec![red_px; 4], 4, 1));
        let img_cmd = Command::Image(ImageCmd {
            image: 2,
            pixmap: pix,
            bounds: Rect {
                x: 0.0,
                y: 0.0,
                width: 40.0,
                height: 40.0,
            },
            fit: ImageFit::Contain,
            opacity: 1.0,
            corner_radius: 0.0,
            corner_radii: None,
        });

        p.draw(&[img_cmd], WHITE, &text);
        let center_px = at(&p, 20, 20);
        assert!(
            center_px.r > 200 && center_px.g < 40 && center_px.b < 40,
            "expected red image strip at center, got {center_px:?}"
        );
        let white_px = PremulRgba8 {
            r: 255,
            g: 255,
            b: 255,
            a: 255,
        };
        let top_bar = at(&p, 20, 5);
        assert_eq!(top_bar, white_px, "top letterbox must not smear edge pixels");
        let bottom_bar = at(&p, 20, 35);
        assert_eq!(bottom_bar, white_px, "bottom letterbox must not smear edge pixels");
    }
}
