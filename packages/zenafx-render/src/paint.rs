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

use std::sync::Arc;

use vello_cpu::color::{AlphaColor, PremulRgba8, Srgb};
use vello_cpu::kurbo::{
    Affine, BezPath, Cap, Join, Point, Rect as KRect, RoundedRect, RoundedRectRadii, Shape, Stroke,
};
use vello_cpu::peniko::{Extend, Fill, ImageQuality, ImageSampler};
use vello_cpu::{Image, ImageSource, Pixmap, RenderContext, Resources};

use super::text::TextEngine;
use super::types::{
    BorderColors, ClipRect, Color, Command, Corners, DecorationCmd, DecorationUnderline, Edges,
    FillRule, ImageCmd, ImageFit, LineCap, LineJoin, Quad, Rect, ScaleTransform, Shadow,
    VectorCmd, VectorPaint,
};

/// Pixel padding around a dirty bounding box to capture AA fringes and strokes.
const DIRTY_PAD: i32 = 4;
/// Merge nearby dirty rectangles separated by at most this many pixels.
const DIRTY_MERGE_GAP: usize = 8;
/// Maximum distinct dirty tiles before falling back to a full-surface rasterize.
const MAX_DIRTY_TILES: usize = 6;
/// Minimum shifted commands required to trigger an automatic scroll-blit.
const MIN_SCROLL_BLIT_CMDS: usize = 4;

/// A vertical or horizontal pixel scroll region that can be blitted in-place.
/// `dx`/`dy` are the content shift in logical DIPs (scrolling down -> `dy < 0`).
/// `node_id` identifies the scrolled container (`0` when unspecified, falling
/// back to clip-containment partitioning).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ScrollBlit {
    pub node_id: u32,
    pub clip: Rect,
    pub dx: f32,
    pub dy: f32,
}

/// Abstract rasterization backend over a frame's display list.
pub trait PaintBackend {
    fn resize(&mut self, width: u16, height: u16);
    fn set_scale(&mut self, scale: f32) {
        let _ = scale;
    }
    fn size(&self) -> (u16, u16);
    fn draw(&mut self, commands: &[Command], background: Color, text: &TextEngine);
    fn draw_timed(&mut self, commands: &[Command], background: Color, text: &TextEngine) -> u64;
    fn draw_with_damage_timed(
        &mut self,
        commands: &[Command],
        background: Color,
        text: &TextEngine,
        dirty_rects: &[Rect],
        scroll_blits: &[ScrollBlit],
    ) -> u64;
    fn pixels(&self) -> &[PremulRgba8];
    fn blit_to(&self, out: &mut [u32]);
    fn blit_rgba_unpremul(&self, out: &mut [u8]);
    fn pixels_rgba_bytes(&self) -> &[u8];
    fn last_dirty_rects(&self) -> usize {
        0
    }
    fn last_scroll_blits(&self) -> usize {
        0
    }
    fn last_damage_rect(&self) -> Option<(u16, u16, u16, u16)> {
        None
    }
    fn cache_hits(&self) -> u64 {
        0
    }
    fn last_tile_reallocs(&self) -> usize {
        0
    }
    fn last_damage_px(&self) -> u64 {
        0
    }
}

#[derive(Clone)]
struct CachedCmd {
    cmd: Command,
    bounds: Rect,
    active_clip: Rect,
    is_clipped: bool,
    has_transform: bool,
    scroller: Option<u32>,
    run_version: u64,
}

#[derive(Default)]
struct FrameCache {
    valid: bool,
    width: u16,
    height: u16,
    scale: f32,
    background: Option<Color>,
    commands: Vec<CachedCmd>,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
struct PixelRect {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
}

/// Maximum cached scratch tiles kept across frames to avoid reallocating
/// multi-megabyte `Pixmap`s when dirty tile dimensions jitter by a few pixels.
const TILE_POOL_CAP: usize = 4;
/// Round scratch tile dimensions up to multiples of this many physical pixels.
const TILE_BUCKET_PX: u16 = 64;

/// A CPU rasterizer sized to one surface, with snapshot-based dirty-rect and
/// scroll-blit damage caching.
pub struct Painter {
    ctx: RenderContext,
    tile_pool: Vec<(RenderContext, Pixmap)>,
    resources: Resources,
    pixmap: Pixmap,
    width: u16,
    height: u16,
    scale: f32,
    cache: FrameCache,
    last_dirty_rects: usize,
    last_scroll_blits: usize,
    last_damage: Option<(u16, u16, u16, u16)>,
    last_damage_px: u64,
    last_tile_reallocs: usize,
    total_tile_reallocs: u64,
    cache_hits: u64,
}

impl Painter {
    pub fn new(width: u16, height: u16) -> Self {
        let (width, height) = (width.max(1), height.max(1));
        Self {
            ctx: RenderContext::new(width, height),
            tile_pool: Vec::with_capacity(TILE_POOL_CAP),
            resources: Resources::new(),
            pixmap: Pixmap::new(width, height),
            width,
            height,
            scale: 1.0,
            cache: FrameCache::default(),
            last_dirty_rects: 0,
            last_scroll_blits: 0,
            last_damage: None,
            last_damage_px: 0,
            last_tile_reallocs: 0,
            total_tile_reallocs: 0,
            cache_hits: 0,
        }
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Set the HiDPI rasterization scale factor (`physical_px / logical_px`).
    /// Display-list commands remain in logical DIPs and are scaled during rasterization.
    pub fn set_scale(&mut self, scale: f32) {
        let next = if scale.is_finite() && scale > 0.0 {
            scale.max(0.25)
        } else {
            1.0
        };
        if (self.scale - next).abs() > f32::EPSILON {
            self.scale = next;
            self.cache.valid = false;
        }
    }

    pub fn size(&self) -> (u16, u16) {
        (self.width, self.height)
    }

    /// Number of dirty-rect tiles rasterized on the most recent draw call
    /// (`0` for a clean cache hit, `1` for full-frame or single-tile draws).
    pub fn last_dirty_rects(&self) -> usize {
        self.last_dirty_rects
    }

    /// Number of scroll-blit operations executed on the most recent draw call.
    pub fn last_scroll_blits(&self) -> usize {
        self.last_scroll_blits
    }

    /// Cumulative clean-frame cache hits (frames skipped in full).
    pub fn cache_hits(&self) -> u64 {
        self.cache_hits
    }

    /// Physical pixel bounding box `(x, y, width, height)` of pixels modified by
    /// the most recent draw call, or `None` on a clean cache hit.
    pub fn last_damage_rect(&self) -> Option<(u16, u16, u16, u16)> {
        self.last_damage
    }

    /// Physical pixel count rasterized during the most recent draw call.
    pub fn last_damage_px(&self) -> u64 {
        self.last_damage_px
    }

    /// Number of scratch tile buffer allocations during the most recent draw call.
    pub fn last_tile_reallocs(&self) -> usize {
        self.last_tile_reallocs
    }

    /// Cumulative scratch tile buffer allocations across all draw calls.
    pub fn total_tile_reallocs(&self) -> u64 {
        self.total_tile_reallocs
    }

    pub fn resize(&mut self, width: u16, height: u16) {
        let (width, height) = (width.max(1), height.max(1));
        if (width, height) == (self.width, self.height) {
            return;
        }
        self.ctx.reset_and_resize(width, height);
        self.tile_pool.clear();
        self.pixmap = Pixmap::new(width, height);
        self.width = width;
        self.height = height;
        self.cache.valid = false;
    }

    /// Draw `commands` over `background` and rasterize. The result is
    /// readable through [`Painter::pixels`] until the next call.
    pub fn draw(&mut self, commands: &[Command], background: Color, text: &TextEngine) {
        let _ = self.draw_timed(commands, background, text);
    }

    /// As [`Painter::draw`], returning the rasterization duration in microseconds.
    pub fn draw_timed(&mut self, commands: &[Command], background: Color, text: &TextEngine) -> u64 {
        self.draw_with_damage_timed(commands, background, text, &[], &[])
    }

    /// Draw `commands` over `background` using optional caller-supplied
    /// `dirty_rects` / `scroll_blits` or automatic command-snapshot diffing.
    pub fn draw_with_damage_timed(
        &mut self,
        commands: &[Command],
        background: Color,
        text: &TextEngine,
        explicit_dirty: &[Rect],
        explicit_scrolls: &[ScrollBlit],
    ) -> u64 {
        self.draw_with_scrollers_timed(commands, background, text, explicit_dirty, explicit_scrolls, &[])
    }

    /// As [`Painter::draw_with_damage_timed`], accepting per-command scroll
    /// container ownership (`cmd_scrollers[i] == Some(scroll_node_id)` for
    /// commands belonging to descendants of `scroll_node_id`) so scroll-blits
    /// cleanly separate scrolled children from stationary container backgrounds
    /// and overlay scrollbar thumbs that share the same clip rect.
    pub fn draw_with_scrollers_timed(
        &mut self,
        commands: &[Command],
        background: Color,
        text: &TextEngine,
        explicit_dirty: &[Rect],
        explicit_scrolls: &[ScrollBlit],
        cmd_scrollers: &[Option<u32>],
    ) -> u64 {
        #[cfg(not(target_arch = "wasm32"))]
        let started = std::time::Instant::now();
        #[cfg(target_arch = "wasm32")]
        let started = ();

        self.last_tile_reallocs = 0;

        let scale = self.scale.max(0.25);
        let logical_w = ((self.width as f32 / scale).ceil() as u32).clamp(1, u16::MAX as u32) as u16;
        let logical_h = ((self.height as f32 / scale).ceil() as u32).clamp(1, u16::MAX as u32) as u16;
        let next = build_snapshot(commands, cmd_scrollers, logical_w, logical_h, text);

        let can_incremental = self.cache.valid
            && self.cache.width == self.width
            && self.cache.height == self.height
            && (self.cache.scale - scale).abs() <= f32::EPSILON
            && self.cache.background == Some(background);

        if can_incremental {
            let mut dirty_rects: Vec<Rect> = explicit_dirty.to_vec();
            let mut blits: usize = 0;
            let mut scroll_damage: Option<PixelRect> = None;

            let union_px = |acc: &mut Option<PixelRect>, r: PixelRect| {
                if r.x1 <= r.x0 || r.y1 <= r.y0 {
                    return;
                }
                *acc = Some(match *acc {
                    Some(a) => PixelRect {
                        x0: a.x0.min(r.x0),
                        y0: a.y0.min(r.y0),
                        x1: a.x1.max(r.x1),
                        y1: a.y1.max(r.y1),
                    },
                    None => r,
                });
            };
            let rect_to_px = |r: Rect, w: u16, h: u16| PixelRect {
                x0: (r.x * scale).floor().clamp(0.0, w as f32) as usize,
                y0: (r.y * scale).floor().clamp(0.0, h as f32) as usize,
                x1: ((r.x + r.width) * scale).ceil().clamp(0.0, w as f32) as usize,
                y1: ((r.y + r.height) * scale).ceil().clamp(0.0, h as f32) as usize,
            };

            if explicit_dirty.is_empty() && explicit_scrolls.is_empty() {
                if snapshots_equal(&self.cache.commands, &next) {
                    self.cache_hits += 1;
                    self.last_dirty_rects = 0;
                    self.last_scroll_blits = 0;
                    self.last_damage = None;
                    self.last_damage_px = 0;
                    return elapsed_us(started);
                }
                if let Some(scroll) = detect_vertical_scroll(&self.cache.commands, &next, scale)
                    && try_vertical_scroll_blit(
                        &mut self.pixmap,
                        self.width,
                        self.height,
                        scale,
                        &scroll,
                        &self.cache.commands,
                        &next,
                        &mut dirty_rects,
                    )
                {
                    blits = 1;
                    union_px(
                        &mut scroll_damage,
                        rect_to_px(scroll.clip.rect, self.width, self.height),
                    );
                } else {
                    diff_commands(&self.cache.commands, &next, 0.0, None, &mut dirty_rects);
                }
            } else if explicit_dirty.is_empty() && explicit_scrolls.len() == 1 {
                let sb = &explicit_scrolls[0];
                if try_explicit_vertical_scroll_blit(
                    &mut self.pixmap,
                    self.width,
                    self.height,
                    scale,
                    sb,
                    &self.cache.commands,
                    &next,
                    &mut dirty_rects,
                ) {
                    blits = 1;
                    union_px(
                        &mut scroll_damage,
                        rect_to_px(sb.clip, self.width, self.height),
                    );
                } else {
                    diff_commands(&self.cache.commands, &next, 0.0, None, &mut dirty_rects);
                }
            } else {
                for sb in explicit_scrolls {
                    if let Some(uncovered) = blit_rect_scroll(&mut self.pixmap, sb, scale) {
                        blits += 1;
                        union_px(
                            &mut scroll_damage,
                            rect_to_px(sb.clip, self.width, self.height),
                        );
                        dirty_rects.push(uncovered);
                    }
                }
                if dirty_rects.is_empty() && blits == 0 {
                    diff_commands(&self.cache.commands, &next, 0.0, None, &mut dirty_rects);
                }
            }

            let tiles = merge_dirty_rects(&dirty_rects, self.width, self.height, scale);
            if tiles.is_empty() && blits == 0 {
                self.cache_hits += 1;
                self.last_dirty_rects = 0;
                self.last_scroll_blits = 0;
                self.last_damage = None;
                self.last_damage_px = 0;
                self.store_snapshot(next, background, scale);
                return elapsed_us(started);
            }

            let total_px = self.width as usize * self.height as usize;
            let dirty_px: usize = tiles.iter().map(|t| (t.x1 - t.x0) * (t.y1 - t.y0)).sum();
            if !tiles.is_empty()
                && tiles.len() <= MAX_DIRTY_TILES
                && dirty_px * 100 < total_px * 55
            {
                let mut damage = scroll_damage;
                for tile in &tiles {
                    self.rasterize_tile(&next, background, text, *tile, scale);
                    union_px(&mut damage, *tile);
                }
                self.last_dirty_rects = tiles.len();
                self.last_scroll_blits = blits;
                self.last_damage_px = dirty_px as u64;
                self.last_damage = damage.map(|r| {
                    (
                        r.x0 as u16,
                        r.y0 as u16,
                        (r.x1 - r.x0) as u16,
                        (r.y1 - r.y0) as u16,
                    )
                });
                self.store_snapshot(next, background, scale);
                return elapsed_us(started);
            } else if tiles.is_empty() && blits > 0 {
                self.last_dirty_rects = 0;
                self.last_scroll_blits = blits;
                self.last_damage_px = 0;
                self.last_damage = scroll_damage.map(|r| {
                    (
                        r.x0 as u16,
                        r.y0 as u16,
                        (r.x1 - r.x0) as u16,
                        (r.y1 - r.y0) as u16,
                    )
                });
                self.store_snapshot(next, background, scale);
                return elapsed_us(started);
            }
        }

        // Full-frame rasterization path.
        draw_full_into(
            &mut self.ctx,
            &mut self.resources,
            &mut self.pixmap,
            self.width,
            self.height,
            scale,
            commands,
            background,
            text,
        );
        self.last_dirty_rects = 1;
        self.last_scroll_blits = 0;
        self.last_damage_px = (self.width as u64) * (self.height as u64);
        self.last_damage = Some((0, 0, self.width, self.height));
        self.store_snapshot(next, background, scale);
        elapsed_us(started)
    }

    fn store_snapshot(&mut self, commands: Vec<CachedCmd>, background: Color, scale: f32) {
        self.cache.valid = true;
        self.cache.width = self.width;
        self.cache.height = self.height;
        self.cache.scale = scale;
        self.cache.background = Some(background);
        self.cache.commands = commands;
    }

    fn rasterize_tile(
        &mut self,
        snapshot: &[CachedCmd],
        background: Color,
        text: &TextEngine,
        tile: PixelRect,
        scale: f32,
    ) {
        let tw = (tile.x1 - tile.x0) as u16;
        let th = (tile.y1 - tile.y0) as u16;
        if tw == 0 || th == 0 {
            return;
        }
        let inv_scale = 1.0 / scale;
        let pad_logical = 2.0 * inv_scale;
        let tile_frect = Rect {
            x: (tile.x0 as f32) * inv_scale - pad_logical,
            y: (tile.y0 as f32) * inv_scale - pad_logical,
            width: (tw as f32) * inv_scale + pad_logical * 2.0,
            height: (th as f32) * inv_scale + pad_logical * 2.0,
        };

        let bw = tw
            .saturating_add(TILE_BUCKET_PX - 1)
            .checked_div(TILE_BUCKET_PX)
            .unwrap_or(1)
            .saturating_mul(TILE_BUCKET_PX)
            .clamp(tw, self.width);
        let bh = th
            .saturating_add(TILE_BUCKET_PX - 1)
            .checked_div(TILE_BUCKET_PX)
            .unwrap_or(1)
            .saturating_mul(TILE_BUCKET_PX)
            .clamp(th, self.height);

        let bucket_area = (bw as usize) * (bh as usize);
        let slot_idx = if let Some((idx, _)) = self
            .tile_pool
            .iter()
            .enumerate()
            .filter(|(_, (_, p))| {
                p.width() >= tw
                    && p.height() >= th
                    && (p.width() as usize) * (p.height() as usize) <= bucket_area * 2
            })
            .min_by_key(|(_, (_, p))| (p.width() as usize) * (p.height() as usize))
        {
            self.tile_pool[idx].0.reset();
            idx
        } else {
            self.last_tile_reallocs += 1;
            self.total_tile_reallocs += 1;
            let entry = (RenderContext::new(bw, bh), Pixmap::new(bw, bh));
            if self.tile_pool.len() < TILE_POOL_CAP {
                self.tile_pool.push(entry);
                self.tile_pool.len() - 1
            } else {
                self.tile_pool.remove(0);
                self.tile_pool.push(entry);
                self.tile_pool.len() - 1
            }
        };
        let (ctx, pixmap) = &mut self.tile_pool[slot_idx];

        ctx.set_transform(Affine::IDENTITY);
        ctx.push_clip_path(&KRect::new(0.0, 0.0, tw as f64, th as f64).to_path(0.1));
        ctx.set_paint(alpha(background));
        ctx.fill_rect(&KRect::new(0.0, 0.0, tw as f64, th as f64));

        let base_xf =
            Affine::translate((-(tile.x0 as f64), -(tile.y0 as f64))) * Affine::scale(scale as f64);
        let mut current_xf = base_xf;
        let mut xf_stack: Vec<Affine> = Vec::new();
        ctx.set_transform(current_xf);

        let (skip_border, pop_borders, trailing_borders) =
            build_clip_border_plan(snapshot.len(), |i| &snapshot[i].cmd);
        let draw_deferred_borders = |ctx: &mut RenderContext,
                                     matched: &[(ScaleTransform, usize)]| {
            for &(q_xf, q_idx) in matched {
                let entry = &snapshot[q_idx];
                if entry.bounds.width <= 0.0
                    || entry.bounds.height <= 0.0
                    || !rects_intersect(&entry.bounds, &tile_frect)
                {
                    continue;
                }
                if let Command::Quad(q) = &entry.cmd {
                    ctx.set_transform(base_xf * scale_affine(q_xf));
                    draw_quad_borders(ctx, q, 0.0, 0.0);
                }
            }
        };

        // Lazily push clips only when at least one intersecting draw command sits
        // inside them, keeping clip stack balanced and skipping clipped subtrees.
        struct PendingClip<'a> {
            clip: &'a ClipRect,
            xf: Affine,
            emitted: bool,
            cmd_idx: usize,
        }
        let mut clip_stack: Vec<PendingClip<'_>> = Vec::new();
        for (idx, entry) in snapshot.iter().enumerate() {
            match &entry.cmd {
                Command::PushClip(c) => {
                    clip_stack.push(PendingClip {
                        clip: c,
                        xf: current_xf,
                        emitted: false,
                        cmd_idx: idx,
                    });
                }
                Command::PopClip => {
                    if let Some(top) = clip_stack.pop() {
                        if top.emitted {
                            ctx.pop_clip_path();
                        }
                        if !pop_borders[idx].is_empty() {
                            draw_deferred_borders(ctx, &pop_borders[idx]);
                            ctx.set_transform(current_xf);
                        }
                        let _ = top.cmd_idx;
                    }
                }
                Command::PushTransform(t) => {
                    xf_stack.push(current_xf);
                    current_xf *= scale_affine(*t);
                    ctx.set_transform(current_xf);
                }
                Command::PopTransform => {
                    current_xf = xf_stack.pop().unwrap_or(base_xf);
                    ctx.set_transform(current_xf);
                }
                _ => {
                    if entry.bounds.width <= 0.0
                        || entry.bounds.height <= 0.0
                        || !rects_intersect(&entry.bounds, &tile_frect)
                    {
                        continue;
                    }
                    let mut pushed_clip = false;
                    for pending in &mut clip_stack {
                        if !pending.emitted {
                            ctx.set_transform(pending.xf);
                            ctx.push_clip_path(&rounded_path(&pending.clip.rect, pending.clip.radii));
                            pending.emitted = true;
                            pushed_clip = true;
                        }
                    }
                    if pushed_clip {
                        ctx.set_transform(current_xf);
                    }
                    draw_single_command_with_border(
                        ctx,
                        &mut self.resources,
                        &entry.cmd,
                        text,
                        current_xf,
                        !skip_border[idx],
                    );
                }
            }
        }
        for pending in clip_stack.into_iter().rev() {
            if pending.emitted {
                ctx.pop_clip_path();
            }
        }
        if !trailing_borders.is_empty() {
            draw_deferred_borders(ctx, &trailing_borders);
        }

        ctx.set_transform(Affine::IDENTITY);
        ctx.pop_clip_path();
        ctx.flush();
        ctx.render(&mut *pixmap, &mut self.resources);

        // Copy tile scanlines into the main surface pixmap.
        let full_w = self.width as usize;
        let tw_usize = tw as usize;
        let src_stride = pixmap.width() as usize;
        let dst = self.pixmap.data_mut();
        let src = pixmap.data();
        for row in 0..(th as usize) {
            let dst_off = (tile.y0 + row) * full_w + tile.x0;
            let src_off = row * src_stride;
            dst[dst_off..dst_off + tw_usize].copy_from_slice(&src[src_off..src_off + tw_usize]);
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

    /// Encode the current rasterized frame (or a node sub-rect scaled by `scale`)
    /// as unpremultiplied RGBA8 PNG bytes.
    pub fn to_png(&self, crop: Option<Rect>, scale: f32) -> Result<Vec<u8>, String> {
        let (w, h) = (self.width as u32, self.height as u32);
        let mut full = vec![0u8; (w as usize) * (h as usize) * 4];
        self.blit_rgba_unpremul(&mut full);
        if let Some(rect) = crop {
            let (cw, ch, cropped) = crop_rgba_unpremul(&full, w, h, rect, scale)
                .ok_or_else(|| "crop bounds lie outside framebuffer".to_owned())?;
            encode_rgba_png(cw, ch, &cropped)
        } else {
            encode_rgba_png(w, h, &full)
        }
    }
}

/// Crop an unpremultiplied RGBA8 framebuffer to `rect` (in logical coordinates
/// scaled by `scale`). Returns `(crop_width, crop_height, cropped_rgba)`.
pub fn crop_rgba_unpremul(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    rect: Rect,
    scale: f32,
) -> Option<(u32, u32, Vec<u8>)> {
    let s = if scale > 0.0 { scale } else { 1.0 };
    let expected = (src_w as usize) * (src_h as usize) * 4;
    if src.len() != expected || src_w == 0 || src_h == 0 {
        return None;
    }
    let x0 = ((rect.x * s).floor() as i64).clamp(0, src_w as i64) as u32;
    let y0 = ((rect.y * s).floor() as i64).clamp(0, src_h as i64) as u32;
    let x1 = (((rect.x + rect.width) * s).ceil() as i64).clamp(0, src_w as i64) as u32;
    let y1 = (((rect.y + rect.height) * s).ceil() as i64).clamp(0, src_h as i64) as u32;
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let cw = x1 - x0;
    let ch = y1 - y0;
    let mut out = Vec::with_capacity((cw as usize) * (ch as usize) * 4);
    let stride = (src_w as usize) * 4;
    let row_bytes = (cw as usize) * 4;
    for y in y0..y1 {
        let start = (y as usize) * stride + (x0 as usize) * 4;
        out.extend_from_slice(&src[start..start + row_bytes]);
    }
    Some((cw, ch, out))
}

/// Encode an unpremultiplied RGBA8 buffer as a PNG byte vector (compatible with
/// both native targets and `wasm32-unknown-unknown`).
pub fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    use image::ImageEncoder as _;
    let expected = (width as usize) * (height as usize) * 4;
    if rgba.len() != expected {
        return Err(format!(
            "RGBA buffer length mismatch: got {}, expected {} ({width}x{height}x4)",
            rgba.len(),
            expected
        ));
    }
    let mut out = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut out);
    encoder
        .write_image(rgba, width, height, image::ExtendedColorType::Rgba8)
        .map_err(|e| format!("PNG encode failed: {e}"))?;
    Ok(out)
}

impl PaintBackend for Painter {
    fn resize(&mut self, width: u16, height: u16) {
        Painter::resize(self, width, height);
    }

    fn set_scale(&mut self, scale: f32) {
        Painter::set_scale(self, scale);
    }

    fn size(&self) -> (u16, u16) {
        Painter::size(self)
    }

    fn draw(&mut self, commands: &[Command], background: Color, text: &TextEngine) {
        Painter::draw(self, commands, background, text);
    }

    fn draw_timed(&mut self, commands: &[Command], background: Color, text: &TextEngine) -> u64 {
        Painter::draw_timed(self, commands, background, text)
    }

    fn draw_with_damage_timed(
        &mut self,
        commands: &[Command],
        background: Color,
        text: &TextEngine,
        dirty_rects: &[Rect],
        scroll_blits: &[ScrollBlit],
    ) -> u64 {
        Painter::draw_with_damage_timed(self, commands, background, text, dirty_rects, scroll_blits)
    }

    fn pixels(&self) -> &[PremulRgba8] {
        Painter::pixels(self)
    }

    fn blit_to(&self, out: &mut [u32]) {
        Painter::blit_to(self, out);
    }

    fn blit_rgba_unpremul(&self, out: &mut [u8]) {
        Painter::blit_rgba_unpremul(self, out);
    }

    fn pixels_rgba_bytes(&self) -> &[u8] {
        Painter::pixels_rgba_bytes(self)
    }

    fn last_dirty_rects(&self) -> usize {
        Painter::last_dirty_rects(self)
    }

    fn last_scroll_blits(&self) -> usize {
        Painter::last_scroll_blits(self)
    }

    fn last_damage_rect(&self) -> Option<(u16, u16, u16, u16)> {
        Painter::last_damage_rect(self)
    }

    fn cache_hits(&self) -> u64 {
        Painter::cache_hits(self)
    }

    fn last_tile_reallocs(&self) -> usize {
        Painter::last_tile_reallocs(self)
    }

    fn last_damage_px(&self) -> u64 {
        Painter::last_damage_px(self)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn elapsed_us(started: std::time::Instant) -> u64 {
    started.elapsed().as_micros() as u64
}

#[cfg(target_arch = "wasm32")]
fn elapsed_us(_started: ()) -> u64 {
    0
}

#[allow(clippy::too_many_arguments)]
fn draw_full_into(
    ctx: &mut RenderContext,
    resources: &mut Resources,
    pixmap: &mut Pixmap,
    width: u16,
    height: u16,
    scale: f32,
    commands: &[Command],
    background: Color,
    text: &TextEngine,
) {
    ctx.reset();
    ctx.set_transform(Affine::IDENTITY);
    ctx.set_paint(alpha(background));
    ctx.fill_rect(&KRect::new(0.0, 0.0, width as f64, height as f64));

    let base_xf = Affine::scale(scale as f64);
    let mut current_xf = base_xf;
    let mut xf_stack: Vec<Affine> = Vec::new();
    ctx.set_transform(current_xf);

    let (skip_border, pop_borders, trailing_borders) =
        build_clip_border_plan(commands.len(), |i| &commands[i]);

    // A component may leave clips unbalanced; the rasterizer must not be
    // left holding them, so they are counted and popped at the end.
    let mut clips = 0usize;
    for (idx, command) in commands.iter().enumerate() {
        match command {
            Command::PushClip(c) => {
                ctx.push_clip_path(&rounded_path(&c.rect, c.radii));
                clips += 1;
            }
            Command::PopClip => {
                if clips > 0 {
                    ctx.pop_clip_path();
                    clips -= 1;
                }
                if !pop_borders[idx].is_empty() {
                    for &(q_xf, q_idx) in &pop_borders[idx] {
                        if let Command::Quad(q) = &commands[q_idx] {
                            ctx.set_transform(base_xf * scale_affine(q_xf));
                            draw_quad_borders(ctx, q, 0.0, 0.0);
                        }
                    }
                    ctx.set_transform(current_xf);
                }
            }
            Command::PushTransform(t) => {
                xf_stack.push(current_xf);
                current_xf *= scale_affine(*t);
                ctx.set_transform(current_xf);
            }
            Command::PopTransform => {
                current_xf = xf_stack.pop().unwrap_or(base_xf);
                ctx.set_transform(current_xf);
            }
            _ => draw_single_command_with_border(
                ctx,
                resources,
                command,
                text,
                current_xf,
                !skip_border[idx],
            ),
        }
    }
    for _ in 0..clips {
        ctx.pop_clip_path();
    }
    if !trailing_borders.is_empty() {
        for &(q_xf, q_idx) in &trailing_borders {
            if let Command::Quad(q) = &commands[q_idx] {
                ctx.set_transform(base_xf * scale_affine(q_xf));
                draw_quad_borders(ctx, q, 0.0, 0.0);
            }
        }
    }

    ctx.set_transform(Affine::IDENTITY);
    ctx.flush();
    ctx.render(pixmap, resources);
}

fn scale_affine(t: ScaleTransform) -> Affine {
    Affine::translate((t.tx as f64, t.ty as f64)) * Affine::scale(t.scale as f64)
}

fn compose_transforms(outer: ScaleTransform, inner: ScaleTransform) -> ScaleTransform {
    ScaleTransform {
        tx: outer.tx + outer.scale * inner.tx,
        ty: outer.ty + outer.scale * inner.ty,
        scale: outer.scale * inner.scale,
    }
}

fn quad_has_borders(q: &Quad) -> bool {
    let widths = q.effective_border_widths();
    let colors = q.effective_border_colors();
    (widths.top > 0.0 && colors.top.is_some())
        || (widths.right > 0.0 && colors.right.is_some())
        || (widths.bottom > 0.0 && colors.bottom.is_some())
        || (widths.left > 0.0 && colors.left.is_some())
}

fn rect_contains_eps(outer: Rect, inner: Rect) -> bool {
    const EPS: f32 = 1e-2;
    inner.x >= outer.x - EPS
        && inner.y >= outer.y - EPS
        && inner.x + inner.width <= outer.x + outer.width + EPS
        && inner.y + inner.height <= outer.y + outer.height + EPS
}

/// Pair bordered `Quad` containers with the `PopClip` command that closes
/// their clipped descendants so container borders paint on top of clipped
/// flush children exactly once without double-blending or changing `Command`
/// output.
fn build_clip_border_plan<'a>(
    len: usize,
    mut get: impl FnMut(usize) -> &'a Command,
) -> (
    Vec<bool>,
    Vec<Vec<(ScaleTransform, usize)>>,
    Vec<(ScaleTransform, usize)>,
) {
    let mut skip_border = vec![false; len];
    let mut pop_borders: Vec<Vec<(ScaleTransform, usize)>> = vec![Vec::new(); len];
    let mut trailing_borders: Vec<(ScaleTransform, usize)> = Vec::new();
    let mut pending_bordered: Vec<(ScaleTransform, usize, Rect)> = Vec::new();
    let mut last_pop_for_quad: Vec<Option<(ScaleTransform, usize)>> = vec![None; len];
    let mut clip_stack: Vec<Vec<(ScaleTransform, usize)>> = Vec::new();
    let mut xf_stack: Vec<ScaleTransform> = Vec::new();
    let mut cur_xf = ScaleTransform::identity();

    for idx in 0..len {
        match get(idx) {
            Command::PushTransform(t) => {
                xf_stack.push(cur_xf);
                cur_xf = compose_transforms(cur_xf, *t);
            }
            Command::PopTransform => {
                cur_xf = xf_stack.pop().unwrap_or_else(ScaleTransform::identity);
            }
            Command::Quad(q) if q.opacity > 0.0 && quad_has_borders(q) => {
                pending_bordered.push((cur_xf, idx, cur_xf.map_rect(q.bounds)));
            }
            Command::PushClip(c) => {
                let mut matched = Vec::new();
                for &(q_xf, q_idx, v_out) in &pending_bordered {
                    let clipped_inside = rect_contains_eps(v_out, c.rect)
                        && (c.rect.width < v_out.width - 0.1 || c.rect.height < v_out.height - 0.1);
                    if clipped_inside {
                        skip_border[q_idx] = true;
                        matched.push((q_xf, q_idx));
                    }
                }
                clip_stack.push(matched);
            }
            Command::PopClip => {
                if let Some(matched) = clip_stack.pop() {
                    for (q_xf, q_idx) in matched {
                        last_pop_for_quad[q_idx] = Some((q_xf, idx));
                    }
                }
            }
            _ => {}
        }
    }

    for (q_idx, entry) in last_pop_for_quad.into_iter().enumerate() {
        if let Some((q_xf, pop_idx)) = entry {
            pop_borders[pop_idx].push((q_xf, q_idx));
        } else if skip_border[q_idx] {
            if let Some(&(q_xf, _, _)) = pending_bordered.iter().find(|&&(_, idx, _)| idx == q_idx) {
                trailing_borders.push((q_xf, q_idx));
            }
        }
    }

    (skip_border, pop_borders, trailing_borders)
}

fn draw_single_command_with_border(
    ctx: &mut RenderContext,
    resources: &mut Resources,
    command: &Command,
    text: &TextEngine,
    base_xf: Affine,
    draw_border: bool,
) {
    match command {
        Command::Quad(q) => draw_quad_inner(ctx, q, 0.0, 0.0, draw_border),
        Command::Glyphs(g) => {
            draw_glyphs(ctx, resources, g.run, g.x, g.y, g.opacity, text, base_xf);
        }
        Command::Vector(v) => draw_vector(ctx, v, base_xf),
        Command::Image(img) => draw_image(ctx, img, base_xf),
        Command::Decoration(d) => draw_decoration(ctx, d, 0.0, 0.0),
        Command::PushClip(_) | Command::PopClip | Command::PushTransform(_) | Command::PopTransform => {}
    }
}

fn draw_quad_borders(ctx: &mut RenderContext, q: &Quad, ox: f32, oy: f32) {
    let opacity = q.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return;
    }
    let bounds = offset_rect(&q.bounds, ox, oy);
    let radii = q.effective_corner_radii();
    let widths = q.effective_border_widths();
    let colors = q.effective_border_colors();
    draw_borders(ctx, &bounds, radii, widths, colors, opacity);
}

fn draw_quad_inner(ctx: &mut RenderContext, q: &Quad, ox: f32, oy: f32, draw_border: bool) {
    let opacity = q.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return;
    }
    let bounds = offset_rect(&q.bounds, ox, oy);
    let radii = q.effective_corner_radii();

    // 1. Subtle outer box shadow (painted behind background).
    if let Some(shadow) = q.shadow {
        draw_shadow(ctx, &bounds, radii, shadow, opacity);
    }

    // 2. Background fill.
    if let Some(fill) = q.background {
        let path = rounded_path(&bounds, radii);
        ctx.set_paint(scale_alpha(fill, opacity));
        ctx.fill_path(&path);
    }

    // 3. Borders (uniform fast path or per-side widths/colors).
    if draw_border {
        let widths = q.effective_border_widths();
        let colors = q.effective_border_colors();
        draw_borders(ctx, &bounds, radii, widths, colors, opacity);
    }

    // 4. External focus ring / outline (painted outside box bounds as an exact
    // filled ring so rounded corners stay smooth without stroke-join artifacts).
    if let Some(outline) = q.outline
        && outline.width > 0.0
        && outline.color.a > 0.0
    {
        let outer_expand = outline.offset + outline.width;
        let outer_rect = expand_rect(&bounds, outer_expand);
        let outer_radii = radii.expand_by(outer_expand);
        let inner_rect = expand_rect(&bounds, outline.offset);
        let inner_radii = radii.expand_by(outline.offset);
        fill_rounded_ring(
            ctx,
            &outer_rect,
            outer_radii,
            &inner_rect,
            inner_radii,
            scale_alpha(outline.color, opacity),
        );
    }
}

fn rounded_ring_path(
    outer_rect: &Rect,
    outer_radii: Corners,
    inner_rect: &Rect,
    inner_radii: Corners,
) -> BezPath {
    let mut ring = rounded_path(outer_rect, outer_radii);
    if inner_rect.width > 0.0 && inner_rect.height > 0.0 {
        let inner_rev = rounded_path(inner_rect, inner_radii).reverse_subpaths();
        ring.extend(inner_rev.elements().iter().copied());
    }
    ring
}

fn fill_rounded_ring(
    ctx: &mut RenderContext,
    outer_rect: &Rect,
    outer_radii: Corners,
    inner_rect: &Rect,
    inner_radii: Corners,
    paint: AlphaColor<Srgb>,
) {
    if outer_rect.width <= 0.0 || outer_rect.height <= 0.0 {
        return;
    }
    let ring = rounded_ring_path(outer_rect, outer_radii, inner_rect, inner_radii);
    ctx.set_paint(paint);
    ctx.fill_path(&ring);
}

fn draw_shadow(
    ctx: &mut RenderContext,
    bounds: &Rect,
    radii: Corners,
    shadow: Shadow,
    opacity: f32,
) {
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
    ctx.set_paint(scale_alpha(shadow.color, opacity));
    if shadow.blur > 0.0 {
        let avg_r =
            (radii.top_left + radii.top_right + radii.bottom_right + radii.bottom_left) * 0.25;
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
        ctx.fill_blurred_rounded_rect(&krect, shadow_radius.min(max_r), std_dev, false);
    } else {
        let shadow_radii = radii.expand_by(shadow.spread);
        let path = rounded_path(&shadow_rect, shadow_radii);
        ctx.fill_path(&path);
    }
}

fn draw_borders(
    ctx: &mut RenderContext,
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
        let inner_rect = inset_rect(bounds, w);
        let inner_radii = radii.inset_by(Edges::all(w));
        fill_rounded_ring(
            ctx,
            bounds,
            radii,
            &inner_rect,
            inner_radii,
            scale_alpha(color, opacity),
        );
        return;
    }

    // General per-side path: compute exact rounded border ring once.
    let t = if has_top { widths.top.max(0.0) } else { 0.0 };
    let r = if has_right { widths.right.max(0.0) } else { 0.0 };
    let b = if has_bottom { widths.bottom.max(0.0) } else { 0.0 };
    let l = if has_left { widths.left.max(0.0) } else { 0.0 };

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

    // If all 4 sides exist and share a single color, fill the exact ring directly
    // without clipping or miter joins.
    if has_top
        && has_right
        && has_bottom
        && has_left
        && colors.top == colors.right
        && colors.top == colors.bottom
        && colors.top == colors.left
    {
        let color = colors.top.expect("checked above");
        fill_rounded_ring(
            ctx,
            bounds,
            radii,
            &inner_rect,
            inner_radii,
            scale_alpha(color, opacity),
        );
        return;
    }

    let ring = rounded_ring_path(bounds, radii, &inner_rect, inner_radii);

    let x0 = bounds.x as f64;
    let y0 = bounds.y as f64;
    let w = bounds.width.max(0.0) as f64;
    let h = bounds.height.max(0.0) as f64;
    let x1 = x0 + w;
    let y1 = y0 + h;
    let cr = clamped_radii(bounds.width, bounds.height, radii);

    // Extend corner miter points past the outer corner radii so rounded corners
    // inside `ring` are never clipped off by tight `(l, t)` inner trapezoids.
    let corner_span = |a_has: bool, a_w: f32, b_has: bool, rad: f64| -> f64 {
        if !a_has {
            0.0
        } else if b_has {
            (a_w as f64).max(rad)
        } else {
            (a_w as f64) + rad
        }
    };
    let mut tl_x = corner_span(has_left, l, has_top, cr.top_left);
    let mut tr_x = corner_span(has_right, r, has_top, cr.top_right);
    let mut bl_x = corner_span(has_left, l, has_bottom, cr.bottom_left);
    let mut br_x = corner_span(has_right, r, has_bottom, cr.bottom_right);
    let mut tl_y = corner_span(has_top, t, has_left, cr.top_left);
    let mut tr_y = corner_span(has_top, t, has_right, cr.top_right);
    let mut bl_y = corner_span(has_bottom, b, has_left, cr.bottom_left);
    let mut br_y = corner_span(has_bottom, b, has_right, cr.bottom_right);

    if tl_x + tr_x > w && tl_x + tr_x > 0.0 {
        let s = w / (tl_x + tr_x);
        tl_x *= s;
        tr_x *= s;
    }
    if bl_x + br_x > w && bl_x + br_x > 0.0 {
        let s = w / (bl_x + br_x);
        bl_x *= s;
        br_x *= s;
    }
    if tl_y + bl_y > h && tl_y + bl_y > 0.0 {
        let s = h / (tl_y + bl_y);
        tl_y *= s;
        bl_y *= s;
    }
    if tr_y + br_y > h && tr_y + br_y > 0.0 {
        let s = h / (tr_y + br_y);
        tr_y *= s;
        br_y *= s;
    }

    let (tl_ix, tl_iy) = (x0 + tl_x, y0 + tl_y);
    let (tr_ix, tr_iy) = (x1 - tr_x, y0 + tr_y);
    let (br_ix, br_iy) = (x1 - br_x, y1 - br_y);
    let (bl_ix, bl_iy) = (x0 + bl_x, y1 - bl_y);

    ctx.push_clip_path(&ring);
    if has_top && let Some(c) = colors.top {
        let trap = trapezoid((x0, y0), (x1, y0), (tr_ix, tr_iy), (tl_ix, tl_iy));
        ctx.set_paint(scale_alpha(c, opacity));
        ctx.fill_path(&trap);
    }
    if has_right && let Some(c) = colors.right {
        let trap = trapezoid((x1, y0), (x1, y1), (br_ix, br_iy), (tr_ix, tr_iy));
        ctx.set_paint(scale_alpha(c, opacity));
        ctx.fill_path(&trap);
    }
    if has_bottom && let Some(c) = colors.bottom {
        let trap = trapezoid((x1, y1), (x0, y1), (bl_ix, bl_iy), (br_ix, br_iy));
        ctx.set_paint(scale_alpha(c, opacity));
        ctx.fill_path(&trap);
    }
    if has_left && let Some(c) = colors.left {
        let trap = trapezoid((x0, y1), (x0, y0), (tl_ix, tl_iy), (bl_ix, bl_iy));
        ctx.set_paint(scale_alpha(c, opacity));
        ctx.fill_path(&trap);
    }
    ctx.pop_clip_path();
}

/// Paint one registered run with its top-left at logical `(x, y)` under `base_xf`.
#[allow(clippy::too_many_arguments)]
fn draw_glyphs(
    ctx: &mut RenderContext,
    resources: &mut Resources,
    run: u32,
    x: f32,
    y: f32,
    opacity: f32,
    text: &TextEngine,
    base_xf: Affine,
) {
    let opacity = opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return;
    }
    let Some(registered) = text.get(run) else {
        return;
    };
    ctx.set_transform(base_xf * Affine::translate((x as f64, y as f64)));

    for line in registered.paint_layout().lines() {
        for item in line.items() {
            let parley::PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                continue;
            };
            let part = glyph_run.style().brush;
            let color = scale_alpha(registered.color_of(part), opacity);
            ctx.set_paint(color);
            let parley_run = glyph_run.run();
            let font = parley_run.font().clone();
            let size = parley_run.font_size();
            let coords = parley_run.normalized_coords();
            ctx.glyph_run(resources, &font)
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
                    ctx.set_paint(color);
                    if underline {
                        let dy = baseline + metrics.underline_offset.abs().max(size * 0.08);
                        let thickness = metrics.underline_size.max(1.0);
                        ctx.fill_rect(&KRect::new(
                            glyph_run.offset() as f64,
                            dy as f64,
                            (glyph_run.offset() + adv) as f64,
                            (dy + thickness) as f64,
                        ));
                    }
                    if strikethrough {
                        let dy =
                            baseline - metrics.strikethrough_offset.abs().max(metrics.ascent * 0.35);
                        let thickness = metrics.strikethrough_size.max(1.0);
                        ctx.fill_rect(&KRect::new(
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
    ctx.set_transform(base_xf);
}

fn draw_vector(ctx: &mut RenderContext, v: &VectorCmd, base_xf: Affine) {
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

    ctx.set_transform(base_xf * transform);
    for layer in &v.layers {
        if let Some(fill) = layer.fill {
            ctx.set_fill_rule(match layer.fill_rule {
                FillRule::NonZero => Fill::NonZero,
                FillRule::EvenOdd => Fill::EvenOdd,
            });
            ctx.set_paint(resolve_paint(fill));
            ctx.fill_path(&layer.path);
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
            ctx.set_paint(resolve_paint(st.paint));
            ctx.set_stroke(stroke);
            ctx.stroke_path(&layer.path);
        }
    }
    ctx.set_fill_rule(Fill::NonZero);
    ctx.set_transform(base_xf);
}

fn draw_image(ctx: &mut RenderContext, img: &ImageCmd, base_xf: Affine) {
    let opacity = img.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 || img.bounds.width <= 0.0 || img.bounds.height <= 0.0 {
        return;
    }
    let iw = img.pixmap.width() as f32;
    let ih = img.pixmap.height() as f32;
    if iw <= 0.0 || ih <= 0.0 {
        return;
    }
    let bounds = img.bounds;
    let bw = bounds.width;
    let bh = bounds.height;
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
    let dx = bounds.x + (bw - dw) * 0.5;
    let dy = bounds.y + (bh - dh) * 0.5;

    let radii = img
        .corner_radii
        .unwrap_or_else(|| Corners::all(img.corner_radius));
    let clip_path = rounded_path(&bounds, radii);
    ctx.push_clip_path(&clip_path);
    ctx.set_transform(base_xf);
    ctx.set_paint_transform(
        Affine::translate((dx as f64, dy as f64))
            * Affine::scale_non_uniform(sx as f64, sy as f64),
    );
    ctx.set_paint(Image {
        image: ImageSource::Pixmap(img.pixmap.clone()),
        sampler: ImageSampler {
            x_extend: Extend::Pad,
            y_extend: Extend::Pad,
            quality: ImageQuality::Medium,
            alpha: opacity,
        },
    });
    ctx.fill_rect(&KRect::new(
        dx as f64,
        dy as f64,
        (dx + dw) as f64,
        (dy + dh) as f64,
    ));
    ctx.set_paint_transform(Affine::IDENTITY);
    ctx.pop_clip_path();
}

fn draw_decoration(ctx: &mut RenderContext, d: &DecorationCmd, ox: f32, oy: f32) {
    let opacity = d.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 || d.bounds.width <= 0.0 || d.bounds.height <= 0.0 {
        return;
    }
    let bounds = offset_rect(&d.bounds, ox, oy);
    let radii = Corners::all(d.corner_radius.max(0.0));
    if let Some(bg) = d.background {
        let path = rounded_path(&bounds, radii);
        ctx.set_paint(scale_alpha(bg, opacity));
        ctx.fill_path(&path);
    }
    if let Some(bc) = d.border_color
        && d.border_width > 0.0
    {
        let inset = inset_rect(&bounds, d.border_width * 0.5);
        let inner_radii = Corners {
            top_left: (radii.top_left - d.border_width * 0.5).max(0.0),
            top_right: (radii.top_right - d.border_width * 0.5).max(0.0),
            bottom_right: (radii.bottom_right - d.border_width * 0.5).max(0.0),
            bottom_left: (radii.bottom_left - d.border_width * 0.5).max(0.0),
        };
        let path = rounded_path(&inset, inner_radii);
        ctx.set_paint(scale_alpha(bc, opacity));
        ctx.set_stroke(Stroke::new(d.border_width as f64));
        ctx.stroke_path(&path);
    }
    if d.underline_style != DecorationUnderline::None {
        let color = d
            .underline_color
            .or(d.border_color)
            .unwrap_or(Color::rgb(0.9, 0.2, 0.2));
        let x0 = bounds.x as f64;
        let x1 = (bounds.x + bounds.width) as f64;
        let y = (bounds.y + bounds.height - 1.5) as f64;
        ctx.set_paint(scale_alpha(color, opacity));
        match d.underline_style {
            DecorationUnderline::None => {}
            DecorationUnderline::Solid => {
                ctx.fill_rect(&KRect::new(x0, y, x1, y + 1.5));
            }
            DecorationUnderline::Dashed => {
                let mut p = BezPath::new();
                p.move_to(Point::new(x0, y));
                p.line_to(Point::new(x1, y));
                ctx.set_stroke(Stroke::new(1.5).with_dashes(0.0, [4.0, 3.0]));
                ctx.stroke_path(&p);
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
                ctx.set_stroke(Stroke::new(1.3).with_caps(Cap::Round).with_join(Join::Round));
                ctx.stroke_path(&p);
            }
        }
    }
}

fn build_snapshot(
    commands: &[Command],
    cmd_scrollers: &[Option<u32>],
    width: u16,
    height: u16,
    text: &TextEngine,
) -> Vec<CachedCmd> {
    let viewport = Rect {
        x: 0.0,
        y: 0.0,
        width: width as f32,
        height: height as f32,
    };
    let mut clip_stack = vec![viewport];
    let mut xf_stack = vec![ScaleTransform::identity()];
    let mut out = Vec::with_capacity(commands.len());
    for (idx, cmd) in commands.iter().enumerate() {
        let cur_xf = *xf_stack.last().unwrap_or(&ScaleTransform::identity());
        let has_transform = !cur_xf.is_identity();
        let scroller = cmd_scrollers.get(idx).copied().flatten();
        match cmd {
            Command::PushClip(c) => {
                let cur = *clip_stack.last().unwrap_or(&viewport);
                let mapped = cur_xf.map_rect(c.rect);
                let next_clip = intersect_rect(&cur, &mapped);
                clip_stack.push(next_clip);
                out.push(CachedCmd {
                    cmd: cmd.clone(),
                    bounds: mapped,
                    active_clip: next_clip,
                    is_clipped: true,
                    has_transform,
                    scroller: None,
                    run_version: 0,
                });
            }
            Command::PopClip => {
                if clip_stack.len() > 1 {
                    clip_stack.pop();
                }
                let cur = *clip_stack.last().unwrap_or(&viewport);
                out.push(CachedCmd {
                    cmd: Command::PopClip,
                    bounds: Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 0.0,
                        height: 0.0,
                    },
                    active_clip: cur,
                    is_clipped: clip_stack.len() > 1,
                    has_transform,
                    scroller: None,
                    run_version: 0,
                });
            }
            Command::PushTransform(t) => {
                let next_xf = compose_transforms(cur_xf, *t);
                xf_stack.push(next_xf);
                let cur = *clip_stack.last().unwrap_or(&viewport);
                out.push(CachedCmd {
                    cmd: cmd.clone(),
                    bounds: Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 0.0,
                        height: 0.0,
                    },
                    active_clip: cur,
                    is_clipped: clip_stack.len() > 1,
                    has_transform: !next_xf.is_identity(),
                    scroller: None,
                    run_version: 0,
                });
            }
            Command::PopTransform => {
                if xf_stack.len() > 1 {
                    xf_stack.pop();
                }
                let cur = *clip_stack.last().unwrap_or(&viewport);
                let now_xf = *xf_stack.last().unwrap_or(&ScaleTransform::identity());
                out.push(CachedCmd {
                    cmd: Command::PopTransform,
                    bounds: Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 0.0,
                        height: 0.0,
                    },
                    active_clip: cur,
                    is_clipped: clip_stack.len() > 1,
                    has_transform: !now_xf.is_identity(),
                    scroller: None,
                    run_version: 0,
                });
            }
            _ => {
                let cur = *clip_stack.last().unwrap_or(&viewport);
                let outer = cur_xf.map_rect(command_outer_bounds(cmd, text));
                let bounds = intersect_rect(&cur, &outer);
                let run_version = match cmd {
                    Command::Glyphs(g) => text.run_version(g.run),
                    _ => 0,
                };
                out.push(CachedCmd {
                    cmd: cmd.clone(),
                    bounds,
                    active_clip: cur,
                    is_clipped: clip_stack.len() > 1,
                    has_transform,
                    scroller,
                    run_version,
                });
            }
        }
    }
    out
}

fn command_outer_bounds(cmd: &Command, text: &TextEngine) -> Rect {
    match cmd {
        Command::Quad(q) => {
            let mut r = expand_rect(&q.bounds, 2.0);
            if let Some(s) = q.shadow
                && s.color.a > 0.0
            {
                let blur_pad = s.blur.max(0.0) * 1.5 + 2.0;
                let sr = Rect {
                    x: q.bounds.x + s.offset_x - s.spread - blur_pad,
                    y: q.bounds.y + s.offset_y - s.spread - blur_pad,
                    width: (q.bounds.width + s.spread * 2.0).max(0.0) + blur_pad * 2.0,
                    height: (q.bounds.height + s.spread * 2.0).max(0.0) + blur_pad * 2.0,
                };
                r = union_rect(&r, &sr);
            }
            if let Some(o) = q.outline
                && o.width > 0.0
                && o.color.a > 0.0
            {
                r = union_rect(&r, &expand_rect(&q.bounds, o.offset.max(0.0) + o.width + 2.0));
            }
            r
        }
        Command::Glyphs(g) => match text.get(g.run) {
            Some(reg) => {
                let layout = reg.paint_layout();
                Rect {
                    x: g.x - 4.0,
                    y: g.y - 4.0,
                    width: layout.full_width() + 8.0,
                    height: layout.height() + 8.0,
                }
            }
            None => Rect {
                x: g.x,
                y: g.y,
                width: 0.0,
                height: 0.0,
            },
        },
        Command::Vector(v) => {
            let max_stroke = v
                .layers
                .iter()
                .filter_map(|l| l.stroke)
                .map(|s| s.width)
                .fold(0.0_f32, f32::max);
            let sx = v.bounds.width / v.view_box.width.max(1e-3);
            let sy = v.bounds.height / v.view_box.height.max(1e-3);
            let pad = max_stroke * ((sx + sy) * 0.5) * 0.5 + 2.0;
            expand_rect(&v.bounds, pad)
        }
        Command::Image(img) => expand_rect(&img.bounds, 2.0),
        Command::Decoration(d) => expand_rect(&d.bounds, d.border_width.max(0.0) * 0.5 + 3.0),
        Command::PushClip(c) => c.rect,
        Command::PopClip | Command::PushTransform(_) | Command::PopTransform => Rect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        },
    }
}

fn snapshots_equal(a: &[CachedCmd], b: &[CachedCmd]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| cached_cmd_eq(x, y, 0.0))
}

fn rect_approx_eq(a: &Rect, b: &Rect) -> bool {
    (a.x - b.x).abs() <= 1e-3
        && (a.y - b.y).abs() <= 1e-3
        && (a.width - b.width).abs() <= 1e-3
        && (a.height - b.height).abs() <= 1e-3
}

fn cached_cmd_eq(a: &CachedCmd, b: &CachedCmd, dy: f32) -> bool {
    if a.run_version != b.run_version {
        return false;
    }
    if dy == 0.0 {
        return match (&a.cmd, &b.cmd) {
            (Command::Image(ia), Command::Image(ib)) => {
                ia == ib && Arc::ptr_eq(&ia.pixmap, &ib.pixmap)
            }
            _ => a.cmd == b.cmd,
        };
    }
    match (&a.cmd, &b.cmd) {
        (Command::Quad(qa), Command::Quad(qb)) => {
            rect_approx_eq(&offset_rect(&qa.bounds, 0.0, dy), &qb.bounds)
                && qa.background == qb.background
                && qa.border_color == qb.border_color
                && qa.border_colors == qb.border_colors
                && qa.border_width == qb.border_width
                && qa.border_widths == qb.border_widths
                && qa.corner_radius == qb.corner_radius
                && qa.corner_radii == qb.corner_radii
                && qa.opacity == qb.opacity
                && qa.shadow == qb.shadow
                && qa.outline == qb.outline
        }
        (Command::Glyphs(ga), Command::Glyphs(gb)) => {
            ga.run == gb.run
                && (ga.x - gb.x).abs() <= 1e-3
                && ((ga.y + dy) - gb.y).abs() <= 1e-3
                && ga.opacity == gb.opacity
        }
        (Command::Decoration(da), Command::Decoration(db)) => {
            rect_approx_eq(&offset_rect(&da.bounds, 0.0, dy), &db.bounds)
                && da.background == db.background
                && da.border_color == db.border_color
                && da.border_width == db.border_width
                && da.corner_radius == db.corner_radius
                && da.underline_style == db.underline_style
                && da.underline_color == db.underline_color
                && da.opacity == db.opacity
        }
        (Command::Vector(va), Command::Vector(vb)) => {
            va.view_box == vb.view_box
                && va.color == vb.color
                && va.opacity == vb.opacity
                && rect_approx_eq(&offset_rect(&va.bounds, 0.0, dy), &vb.bounds)
                && va.layers == vb.layers
        }
        (Command::Image(ia), Command::Image(ib)) => {
            Arc::ptr_eq(&ia.pixmap, &ib.pixmap)
                && ia.image == ib.image
                && rect_approx_eq(&offset_rect(&ia.bounds, 0.0, dy), &ib.bounds)
                && ia.fit == ib.fit
                && ia.opacity == ib.opacity
                && ia.corner_radius == ib.corner_radius
                && ia.corner_radii == ib.corner_radii
        }
        (Command::PushClip(ca), Command::PushClip(cb)) => {
            ca.radii == cb.radii
                && (ca.rect == cb.rect || rect_approx_eq(&offset_rect(&ca.rect, 0.0, dy), &cb.rect))
        }
        (Command::PopClip, Command::PopClip) => true,
        (Command::PushTransform(ta), Command::PushTransform(tb)) => dy == 0.0 && ta == tb,
        (Command::PopTransform, Command::PopTransform) => true,
        _ => false,
    }
}

fn diff_commands(
    old: &[CachedCmd],
    next: &[CachedCmd],
    dy: f32,
    old_clip: Option<Rect>,
    dirty: &mut Vec<Rect>,
) {
    const WINDOW: usize = 64;
    let push_old = |r: &Rect, dirty: &mut Vec<Rect>| {
        if dy != 0.0 {
            let shifted = offset_rect(r, 0.0, dy);
            let clipped = match old_clip {
                Some(clip) => intersect_rect(&shifted, &clip),
                None => shifted,
            };
            push_non_empty(&clipped, dirty);
        } else {
            push_non_empty(r, dirty);
        }
    };
    let mut i = 0usize;
    let mut j = 0usize;
    while i < old.len() && j < next.len() {
        if cached_cmd_eq(&old[i], &next[j], dy) {
            i += 1;
            j += 1;
            continue;
        }
        let mut matched = false;
        for k in 1..=WINDOW {
            if j + k < next.len() && cached_cmd_eq(&old[i], &next[j + k], dy) {
                for item in &next[j..j + k] {
                    push_non_empty(&item.bounds, dirty);
                }
                j += k;
                matched = true;
                break;
            }
            if i + k < old.len() && cached_cmd_eq(&old[i + k], &next[j], dy) {
                for item in &old[i..i + k] {
                    push_old(&item.bounds, dirty);
                }
                i += k;
                matched = true;
                break;
            }
        }
        if !matched {
            push_old(&old[i].bounds, dirty);
            push_non_empty(&next[j].bounds, dirty);
            i += 1;
            j += 1;
        }
    }
    while i < old.len() {
        push_old(&old[i].bounds, dirty);
        i += 1;
    }
    while j < next.len() {
        push_non_empty(&next[j].bounds, dirty);
        j += 1;
    }
}

struct ScrollPlan {
    clip: ClipRect,
    old_start: usize,
    old_end: usize,
    new_start: usize,
    new_end: usize,
    dy: f32,
}

fn detect_vertical_scroll(old: &[CachedCmd], next: &[CachedCmd], scale: f32) -> Option<ScrollPlan> {
    let old_clips = find_top_scroll_clips(old);
    let new_clips = find_top_scroll_clips(next);

    let mut best: Option<(usize, ScrollPlan)> = None;
    for (nc, ns, ne) in &new_clips {
        if !nc.radii.is_zero() || nc.rect.width < 16.0 || nc.rect.height < 16.0 {
            continue;
        }
        let Some(&(_oc, os, oe)) = old_clips.iter().find(|(c, _, _)| *c == *nc) else {
            continue;
        };
        let has_transform = old[os..oe]
            .iter()
            .chain(&next[*ns..*ne])
            .any(|c| matches!(c.cmd, Command::PushTransform(_) | Command::PopTransform));
        if has_transform {
            continue;
        }
        // Look for a dominant physical-pixel-aligned vertical delta among matching runs/quads.
        let mut dy_counts: Vec<(i32, f32, usize)> = Vec::new();
        for nj in *ns..*ne {
            let Some(ny) = command_y(&next[nj].cmd) else {
                continue;
            };
            for oi in os..oe {
                if old[oi].run_version != next[nj].run_version {
                    continue;
                }
                let Some(oy) = command_y(&old[oi].cmd) else {
                    continue;
                };
                let delta = ny - oy;
                let phys_raw = delta * scale;
                let phys_dy = phys_raw.round() as i32;
                if phys_dy == 0 || (phys_raw - phys_dy as f32).abs() > 1e-3 {
                    continue;
                }
                if delta.abs() >= nc.rect.height {
                    continue;
                }
                let logical_dy = phys_dy as f32 / scale;
                if cached_cmd_eq(&old[oi], &next[nj], logical_dy) {
                    if let Some(entry) = dy_counts.iter_mut().find(|(p, _, _)| *p == phys_dy) {
                        entry.2 += 1;
                    } else {
                        dy_counts.push((phys_dy, logical_dy, 1));
                    }
                    break;
                }
            }
        }
        if let Some((_, dy, count)) = dy_counts.into_iter().max_by_key(|(_, _, c)| *c)
            && count >= MIN_SCROLL_BLIT_CMDS
            && best.as_ref().is_none_or(|(bc, _)| count > *bc)
        {
            best = Some((
                count,
                ScrollPlan {
                    clip: *nc,
                    old_start: os,
                    old_end: oe,
                    new_start: *ns,
                    new_end: *ne,
                    dy,
                },
            ));
        }
    }
    best.map(|(_, plan)| plan)
}

#[allow(clippy::too_many_arguments)]
fn try_vertical_scroll_blit(
    pixmap: &mut Pixmap,
    width: u16,
    height: u16,
    scale: f32,
    scroll: &ScrollPlan,
    old: &[CachedCmd],
    next: &[CachedCmd],
    dirty_rects: &mut Vec<Rect>,
) -> bool {
    let raw_shift = scroll.dy * scale;
    let phys_dy = raw_shift.round() as i32;
    if phys_dy == 0 || (raw_shift - phys_dy as f32).abs() > 1e-3 {
        return false;
    }
    let clip_rect = scroll.clip.rect;
    let bx0 = (clip_rect.x * scale).ceil().clamp(0.0, width as f32) as usize;
    let by0 = (clip_rect.y * scale).ceil().clamp(0.0, height as f32) as usize;
    let bx1 = ((clip_rect.x + clip_rect.width) * scale)
        .floor()
        .clamp(0.0, width as f32) as usize;
    let by1 = ((clip_rect.y + clip_rect.height) * scale)
        .floor()
        .clamp(0.0, height as f32) as usize;
    let bh = by1.saturating_sub(by0);
    let bw = bx1.saturating_sub(bx0);
    let shift = phys_dy.unsigned_abs() as usize;
    if bw < 16 || bh < 16 || shift == 0 || shift >= bh {
        return false;
    }

    // Verify everything painted behind the scroll clip inside `clip_rect`
    // is a uniform solid fill (or clean surface background) so shifting pixels
    // vertically is exact.
    let inv_scale = 1.0 / scale;
    let blit_frect = Rect {
        x: bx0 as f32 * inv_scale,
        y: by0 as f32 * inv_scale,
        width: bw as f32 * inv_scale,
        height: bh as f32 * inv_scale,
    };
    if !is_uniform_behind_blit(&old[..scroll.old_start], &blit_frect)
        || !is_uniform_behind_blit(&next[..scroll.new_start], &blit_frect)
    {
        return false;
    }

    blit_vertical_slice(pixmap, bx0, by0, bx1, by1, phys_dy);

    let pad_l = 2.0 * inv_scale;
    let uncovered = if phys_dy < 0 {
        let u_top = (by1 - shift) as f32 * inv_scale - inv_scale;
        Rect {
            x: clip_rect.x,
            y: u_top,
            width: clip_rect.width,
            height: (clip_rect.y + clip_rect.height) - u_top + pad_l,
        }
    } else {
        let u_bot = (by0 + shift) as f32 * inv_scale;
        Rect {
            x: clip_rect.x,
            y: clip_rect.y,
            width: clip_rect.width,
            height: u_bot - clip_rect.y + pad_l,
        }
    };
    dirty_rects.push(uncovered);

    if (by0 as f32 * inv_scale - clip_rect.y).abs() > 1e-3 || phys_dy < 0 {
        dirty_rects.push(Rect {
            x: clip_rect.x,
            y: clip_rect.y,
            width: clip_rect.width,
            height: pad_l,
        });
    }
    if ((clip_rect.y + clip_rect.height) - by1 as f32 * inv_scale).abs() > 1e-3 || phys_dy > 0 {
        dirty_rects.push(Rect {
            x: clip_rect.x,
            y: (by1 as f32 * inv_scale - pad_l).max(clip_rect.y),
            width: clip_rect.width,
            height: pad_l + inv_scale,
        });
    }

    diff_commands(
        &old[..scroll.old_start],
        &next[..scroll.new_start],
        0.0,
        None,
        dirty_rects,
    );
    diff_commands(
        &old[scroll.old_start..scroll.old_end],
        &next[scroll.new_start..scroll.new_end],
        scroll.dy,
        Some(clip_rect),
        dirty_rects,
    );
    diff_commands(
        &old[scroll.old_end..],
        &next[scroll.new_end..],
        0.0,
        None,
        dirty_rects,
    );

    dirty_overlaid_after_blit(
        &old[scroll.old_end..],
        &next[scroll.new_end..],
        &blit_frect,
        scroll.dy,
        dirty_rects,
    );
    true
}

fn is_draw_cmd(cmd: &Command) -> bool {
    !matches!(
        cmd,
        Command::PushClip(_) | Command::PopClip | Command::PushTransform(_) | Command::PopTransform
    )
}

/// Exact rendered bounds of `c` without the `+2px` AA padding that
/// `command_outer_bounds` adds to plain quads/images, so touching adjacent
/// sibling panes (breadcrumb bars, split dividers, status bars, side-by-side
/// panes) do not falsely appear to overlap a scroll-blit region.
fn command_visual_bounds(c: &CachedCmd) -> Rect {
    match &c.cmd {
        Command::Quad(q) if !c.has_transform => {
            let has_halo = q.shadow.is_some_and(|s| s.color.a > 0.0)
                || q.outline.is_some_and(|o| o.width > 0.0 && o.color.a > 0.0);
            if has_halo {
                c.bounds
            } else {
                intersect_rect(&c.active_clip, &q.bounds)
            }
        }
        Command::Image(img) if !c.has_transform => intersect_rect(&c.active_clip, &img.bounds),
        _ => c.bounds,
    }
}

/// Check that every draw command painted behind `blit_frect` either does not
/// visually intersect `blit_frect` or is a uniform solid fill covering all of
/// `blit_frect` (without borders, rounded corners, shadows, or outlines inside
/// the blitted region).
fn is_uniform_behind_blit(cmds: &[CachedCmd], blit_frect: &Rect) -> bool {
    for c in cmds {
        if !is_draw_cmd(&c.cmd) {
            continue;
        }
        let vis = command_visual_bounds(c);
        if vis.width <= 0.0 || vis.height <= 0.0 || !rects_intersect(&vis, blit_frect) {
            continue;
        }
        match &c.cmd {
            Command::Quad(q) if !c.has_transform => {
                let has_halo = q.shadow.is_some_and(|s| s.color.a > 0.0)
                    || q.outline.is_some_and(|o| o.width > 0.0 && o.color.a > 0.0);
                if has_halo {
                    return false;
                }
                let bc = q.border_colors.unwrap_or(BorderColors {
                    top: q.border_color,
                    right: q.border_color,
                    bottom: q.border_color,
                    left: q.border_color,
                });
                let raw_bw = q.border_widths.unwrap_or(Edges::all(q.border_width.max(0.0)));
                let bw_l = if bc.left.is_some_and(|col| col.a > 0.0) {
                    raw_bw.left.max(0.0)
                } else {
                    0.0
                };
                let bw_r = if bc.right.is_some_and(|col| col.a > 0.0) {
                    raw_bw.right.max(0.0)
                } else {
                    0.0
                };
                let bw_t = if bc.top.is_some_and(|col| col.a > 0.0) {
                    raw_bw.top.max(0.0)
                } else {
                    0.0
                };
                let bw_b = if bc.bottom.is_some_and(|col| col.a > 0.0) {
                    raw_bw.bottom.max(0.0)
                } else {
                    0.0
                };
                let has_fill = q.background.is_some_and(|bg| bg.a > 0.0);
                if !has_fill && bw_l <= 0.0 && bw_r <= 0.0 && bw_t <= 0.0 && bw_b <= 0.0 {
                    continue;
                }
                let radii = q
                    .corner_radii
                    .unwrap_or(Corners::all(q.corner_radius.max(0.0)));
                let max_r = radii
                    .top_left
                    .max(radii.top_right)
                    .max(radii.bottom_right)
                    .max(radii.bottom_left);
                let inset_l = bw_l.max(max_r);
                let inset_r = bw_r.max(max_r);
                let inset_t = bw_t.max(max_r);
                let inset_b = bw_b.max(max_r);
                let interior = Rect {
                    x: q.bounds.x + inset_l,
                    y: q.bounds.y + inset_t,
                    width: (q.bounds.width - inset_l - inset_r).max(0.0),
                    height: (q.bounds.height - inset_t - inset_b).max(0.0),
                };
                if rect_contains(&c.active_clip, blit_frect)
                    && rect_contains(&interior, blit_frect)
                {
                    continue;
                }
                return false;
            }
            _ => return false,
        }
    }
    true
}

/// Mark dirty any regions inside `blit_frect` affected by commands painted on
/// top of the scroll container (e.g. scrollbar thumbs, overlays): both where
/// previous-frame pixels were shifted by `dy` (clearing ghosts) and where
/// current-frame commands sit (repainting them cleanly over scrolled content).
/// Touching sibling panes painted after the scroll view do not visually
/// intersect `blit_frect` and are ignored.
fn dirty_overlaid_after_blit(
    old_after: &[CachedCmd],
    next_after: &[CachedCmd],
    blit_frect: &Rect,
    dy: f32,
    dirty_rects: &mut Vec<Rect>,
) {
    for c in old_after {
        if !is_draw_cmd(&c.cmd) {
            continue;
        }
        let vis = command_visual_bounds(c);
        if vis.width > 0.0 && vis.height > 0.0 && rects_intersect(&vis, blit_frect) {
            let clipped = intersect_rect(&c.bounds, blit_frect);
            let shifted = intersect_rect(&offset_rect(&clipped, 0.0, dy), blit_frect);
            push_non_empty(&shifted, dirty_rects);
        }
    }
    for c in next_after {
        if !is_draw_cmd(&c.cmd) {
            continue;
        }
        let vis = command_visual_bounds(c);
        if vis.width > 0.0 && vis.height > 0.0 && rects_intersect(&vis, blit_frect) {
            push_non_empty(&c.bounds, dirty_rects);
        }
    }
}

/// Blit an explicit vertical scroll region supplied by `RenderCore::draw`,
/// handling fragmented nested clips (rounded tables, code blocks, spilled
/// icons), physical-pixel fractional deltas (e.g. `.5` at 2x Retina),
/// scrollbar thumbs, and overlapping overlays in $O(N)$.
#[allow(clippy::too_many_arguments)]
fn try_explicit_vertical_scroll_blit(
    pixmap: &mut Pixmap,
    width: u16,
    height: u16,
    scale: f32,
    sb: &ScrollBlit,
    old: &[CachedCmd],
    next: &[CachedCmd],
    dirty_rects: &mut Vec<Rect>,
) -> bool {
    if sb.dx.abs() > 1e-4 || sb.dy.abs() <= 1e-4 {
        return false;
    }
    let raw_shift = sb.dy * scale;
    let phys_dy = raw_shift.round() as i32;
    if phys_dy == 0 || (raw_shift - phys_dy as f32).abs() > 1e-3 {
        return false;
    }
    let clip_rect = sb.clip;
    let bx0 = (clip_rect.x * scale).ceil().clamp(0.0, width as f32) as usize;
    let by0 = (clip_rect.y * scale).ceil().clamp(0.0, height as f32) as usize;
    let bx1 = ((clip_rect.x + clip_rect.width) * scale)
        .floor()
        .clamp(0.0, width as f32) as usize;
    let by1 = ((clip_rect.y + clip_rect.height) * scale)
        .floor()
        .clamp(0.0, height as f32) as usize;
    let bh = by1.saturating_sub(by0);
    let bw = bx1.saturating_sub(bx0);
    let shift = phys_dy.unsigned_abs() as usize;
    if bw < 16 || bh < 16 || shift == 0 || shift >= bh {
        return false;
    }

    let has_scroller_tags = sb.node_id != 0
        && old.iter().any(|c| c.scroller == Some(sb.node_id))
        && next.iter().any(|c| c.scroller == Some(sb.node_id));
    let is_inside = |c: &CachedCmd| {
        if has_scroller_tags {
            c.scroller == Some(sb.node_id)
        } else {
            c.is_clipped && rect_contains(&clip_rect, &c.active_clip)
        }
    };
    let first_inside_old = old
        .iter()
        .position(|c| is_draw_cmd(&c.cmd) && is_inside(c))
        .unwrap_or(old.len());
    let first_inside_new = next
        .iter()
        .position(|c| is_draw_cmd(&c.cmd) && is_inside(c))
        .unwrap_or(next.len());
    if first_inside_old == old.len() || first_inside_new == next.len() {
        return false;
    }

    let inv_scale = 1.0 / scale;
    let blit_frect = Rect {
        x: bx0 as f32 * inv_scale,
        y: by0 as f32 * inv_scale,
        width: bw as f32 * inv_scale,
        height: bh as f32 * inv_scale,
    };

    // Everything painted behind the scroll clip inside `blit_frect` (both old
    // and next frame) must be uniform solid fill or lie outside `blit_frect`.
    if !is_uniform_behind_blit(&old[..first_inside_old], &blit_frect)
        || !is_uniform_behind_blit(&next[..first_inside_new], &blit_frect)
    {
        return false;
    }

    // Reject if any inside command uses a non-identity transform.
    if old[first_inside_old..]
        .iter()
        .chain(&next[first_inside_new..])
        .any(|c| is_draw_cmd(&c.cmd) && is_inside(c) && c.has_transform)
    {
        return false;
    }

    blit_vertical_slice(pixmap, bx0, by0, bx1, by1, phys_dy);

    let pad_l = 2.0 * inv_scale;
    let uncovered = if phys_dy < 0 {
        let u_top = (by1 - shift) as f32 * inv_scale - inv_scale;
        Rect {
            x: clip_rect.x,
            y: u_top,
            width: clip_rect.width,
            height: (clip_rect.y + clip_rect.height) - u_top + pad_l,
        }
    } else {
        let u_bot = (by0 + shift) as f32 * inv_scale;
        Rect {
            x: clip_rect.x,
            y: clip_rect.y,
            width: clip_rect.width,
            height: u_bot - clip_rect.y + pad_l,
        }
    };
    dirty_rects.push(uncovered);

    if (by0 as f32 * inv_scale - clip_rect.y).abs() > 1e-3 || phys_dy < 0 {
        dirty_rects.push(Rect {
            x: clip_rect.x,
            y: clip_rect.y,
            width: clip_rect.width,
            height: pad_l,
        });
    }
    if ((clip_rect.y + clip_rect.height) - by1 as f32 * inv_scale).abs() > 1e-3 || phys_dy > 0 {
        dirty_rects.push(Rect {
            x: clip_rect.x,
            y: (by1 as f32 * inv_scale - pad_l).max(clip_rect.y),
            width: clip_rect.width,
            height: pad_l + inv_scale,
        });
    }

    // Partition draw commands into before / inside / after so fragmented nested
    // clips inside the scroll container are diffed uniformly at `sb.dy`, while
    // scrollbar thumbs and overlays painted on top are diffed at `0.0` and
    // repainted wherever they (or their shifted previous-frame pixels) overlap
    // `blit_frect`.
    let old_before: Vec<CachedCmd> = old[..first_inside_old]
        .iter()
        .filter(|c| is_draw_cmd(&c.cmd))
        .cloned()
        .collect();
    let next_before: Vec<CachedCmd> = next[..first_inside_new]
        .iter()
        .filter(|c| is_draw_cmd(&c.cmd))
        .cloned()
        .collect();

    let mut old_inside = Vec::new();
    let mut old_after = Vec::new();
    for c in &old[first_inside_old..] {
        if !is_draw_cmd(&c.cmd) {
            continue;
        }
        if is_inside(c) {
            old_inside.push(c.clone());
        } else {
            old_after.push(c.clone());
        }
    }

    let mut next_inside = Vec::new();
    let mut next_after = Vec::new();
    for c in &next[first_inside_new..] {
        if !is_draw_cmd(&c.cmd) {
            continue;
        }
        if is_inside(c) {
            next_inside.push(c.clone());
        } else {
            next_after.push(c.clone());
        }
    }

    diff_commands(&old_before, &next_before, 0.0, None, dirty_rects);
    diff_commands(
        &old_inside,
        &next_inside,
        sb.dy,
        Some(clip_rect),
        dirty_rects,
    );
    diff_commands(&old_after, &next_after, 0.0, None, dirty_rects);
    dirty_overlaid_after_blit(&old_after, &next_after, &blit_frect, sb.dy, dirty_rects);
    true
}

fn find_top_scroll_clips(cmds: &[CachedCmd]) -> Vec<(ClipRect, usize, usize)> {
    let mut stack: Vec<(ClipRect, usize)> = Vec::new();
    let mut out = Vec::new();
    for (idx, c) in cmds.iter().enumerate() {
        match &c.cmd {
            Command::PushClip(clip) => stack.push((*clip, idx + 1)),
            Command::PopClip => {
                if let Some((clip, start)) = stack.pop()
                    && idx > start
                {
                    out.push((clip, start, idx));
                }
            }
            _ => {}
        }
    }
    out
}

fn command_y(cmd: &Command) -> Option<f32> {
    match cmd {
        Command::Quad(q) => Some(q.bounds.y),
        Command::Glyphs(g) => Some(g.y),
        Command::Decoration(d) => Some(d.bounds.y),
        Command::Vector(v) => Some(v.bounds.y),
        Command::Image(img) => Some(img.bounds.y),
        Command::PushClip(_)
        | Command::PopClip
        | Command::PushTransform(_)
        | Command::PopTransform => None,
    }
}

fn blit_rect_scroll(pixmap: &mut Pixmap, sb: &ScrollBlit, scale: f32) -> Option<Rect> {
    if sb.dx.abs() > 1e-4 || sb.dy.abs() <= 1e-4 {
        return None;
    }
    let raw_shift = sb.dy * scale;
    let phys_dy = raw_shift.round() as i32;
    if phys_dy == 0 || (raw_shift - phys_dy as f32).abs() > 1e-3 {
        return None;
    }
    let w = pixmap.width() as f32;
    let h = pixmap.height() as f32;
    let bx0 = (sb.clip.x * scale).ceil().clamp(0.0, w) as usize;
    let by0 = (sb.clip.y * scale).ceil().clamp(0.0, h) as usize;
    let bx1 = ((sb.clip.x + sb.clip.width) * scale).floor().clamp(0.0, w) as usize;
    let by1 = ((sb.clip.y + sb.clip.height) * scale).floor().clamp(0.0, h) as usize;
    let bh = by1.saturating_sub(by0);
    let shift = phys_dy.unsigned_abs() as usize;
    if bx1 <= bx0 || shift == 0 || shift >= bh {
        return None;
    }
    blit_vertical_slice(pixmap, bx0, by0, bx1, by1, phys_dy);
    let inv_scale = 1.0 / scale;
    Some(if phys_dy < 0 {
        Rect {
            x: bx0 as f32 * inv_scale,
            y: (by1 - shift) as f32 * inv_scale,
            width: (bx1 - bx0) as f32 * inv_scale,
            height: shift as f32 * inv_scale,
        }
    } else {
        Rect {
            x: bx0 as f32 * inv_scale,
            y: by0 as f32 * inv_scale,
            width: (bx1 - bx0) as f32 * inv_scale,
            height: shift as f32 * inv_scale,
        }
    })
}

fn blit_vertical_slice(
    pixmap: &mut Pixmap,
    bx0: usize,
    by0: usize,
    bx1: usize,
    by1: usize,
    dy: i32,
) {
    let full_w = pixmap.width() as usize;
    let row_len = bx1 - bx0;
    let shift = dy.unsigned_abs() as usize;
    let data = pixmap.data_mut();
    if dy < 0 {
        for y in by0..(by1 - shift) {
            let src_start = (y + shift) * full_w + bx0;
            let dst_start = y * full_w + bx0;
            data.copy_within(src_start..src_start + row_len, dst_start);
        }
    } else if dy > 0 {
        for y in ((by0 + shift)..by1).rev() {
            let src_start = (y - shift) * full_w + bx0;
            let dst_start = y * full_w + bx0;
            data.copy_within(src_start..src_start + row_len, dst_start);
        }
    }
}

fn merge_dirty_rects(rects: &[Rect], width: u16, height: u16, scale: f32) -> Vec<PixelRect> {
    let w = width as i32;
    let h = height as i32;
    let pad = ((DIRTY_PAD as f32) * scale).ceil() as i32;
    let mut out: Vec<PixelRect> = Vec::with_capacity(rects.len());
    for r in rects {
        if r.width <= 0.0 || r.height <= 0.0 {
            continue;
        }
        let x0 = ((r.x * scale).floor() as i32 - pad).clamp(0, w) as usize;
        let y0 = ((r.y * scale).floor() as i32 - pad).clamp(0, h) as usize;
        let x1 = (((r.x + r.width) * scale).ceil() as i32 + pad).clamp(0, w) as usize;
        let y1 = (((r.y + r.height) * scale).ceil() as i32 + pad).clamp(0, h) as usize;
        if x1 > x0 && y1 > y0 {
            out.push(PixelRect { x0, y0, x1, y1 });
        }
    }
    loop {
        let mut merged_any = false;
        let mut i = 0;
        while i < out.len() {
            let mut j = i + 1;
            while j < out.len() {
                if pixel_rects_near(&out[i], &out[j], DIRTY_MERGE_GAP) {
                    let u = PixelRect {
                        x0: out[i].x0.min(out[j].x0),
                        y0: out[i].y0.min(out[j].y0),
                        x1: out[i].x1.max(out[j].x1),
                        y1: out[i].y1.max(out[j].y1),
                    };
                    let area_i = (out[i].x1 - out[i].x0) * (out[i].y1 - out[i].y0);
                    let area_j = (out[j].x1 - out[j].x0) * (out[j].y1 - out[j].y0);
                    let area_u = (u.x1 - u.x0) * (u.y1 - u.y0);
                    // Avoid L-shaped merges (e.g. a full-width scroll strip +
                    // narrow vertical scrollbar thumb) that would blow up the
                    // rasterized area by 10x+.
                    if area_u * 2 <= (area_i + area_j) * 3 {
                        out.remove(j);
                        out[i] = u;
                        merged_any = true;
                        continue;
                    }
                }
                j += 1;
            }
            i += 1;
        }
        if !merged_any {
            break;
        }
    }
    out
}

fn pixel_rects_near(a: &PixelRect, b: &PixelRect, gap: usize) -> bool {
    a.x0 <= b.x1.saturating_add(gap)
        && b.x0 <= a.x1.saturating_add(gap)
        && a.y0 <= b.y1.saturating_add(gap)
        && b.y0 <= a.y1.saturating_add(gap)
}

fn push_non_empty(r: &Rect, out: &mut Vec<Rect>) {
    if r.width > 0.0 && r.height > 0.0 {
        out.push(*r);
    }
}

fn offset_rect(r: &Rect, ox: f32, oy: f32) -> Rect {
    Rect {
        x: r.x + ox,
        y: r.y + oy,
        width: r.width,
        height: r.height,
    }
}

fn intersect_rect(a: &Rect, b: &Rect) -> Rect {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = (a.x + a.width).min(b.x + b.width);
    let y1 = (a.y + a.height).min(b.y + b.height);
    Rect {
        x: x0,
        y: y0,
        width: (x1 - x0).max(0.0),
        height: (y1 - y0).max(0.0),
    }
}

fn union_rect(a: &Rect, b: &Rect) -> Rect {
    if a.width <= 0.0 || a.height <= 0.0 {
        return *b;
    }
    if b.width <= 0.0 || b.height <= 0.0 {
        return *a;
    }
    let x0 = a.x.min(b.x);
    let y0 = a.y.min(b.y);
    let x1 = (a.x + a.width).max(b.x + b.width);
    let y1 = (a.y + a.height).max(b.y + b.height);
    Rect {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    }
}

fn rects_intersect(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.width
        && a.x + a.width > b.x
        && a.y < b.y + b.height
        && a.y + a.height > b.y
}

fn rect_contains(outer: &Rect, inner: &Rect) -> bool {
    outer.x <= inner.x
        && outer.y <= inner.y
        && outer.x + outer.width >= inner.x + inner.width
        && outer.y + outer.height >= inner.y + inner.height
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
        .to_path(0.01)
    } else {
        KRect::new(x0, y0, x1, y1).to_path(0.01)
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

        // Rounded external focus ring and pill 1px border have continuous corner arcs at 1x and 2x.
        for scale in [1.0_f32, 2.0_f32] {
            let w = (160.0 * scale) as u16;
            let h = (80.0 * scale) as u16;
            let mut pr = Painter::new(w, h);
            pr.set_scale(scale);
            let ring_quad = Quad {
                bounds: Rect {
                    x: 20.0,
                    y: 20.0,
                    width: 100.0,
                    height: 36.0,
                },
                background: Some(WHITE),
                border_color: Some(Color::rgb(0.85, 0.15, 0.15)),
                border_colors: None,
                border_width: 1.0,
                border_widths: None,
                corner_radius: 9999.0,
                corner_radii: None,
                opacity: 1.0,
                shadow: None,
                outline: Some(crate::types::Outline {
                    width: 2.0,
                    color: Color::rgb(0.1, 0.45, 0.95),
                    offset: 2.0,
                }),
            };
            pr.draw(&[Command::Quad(ring_quad)], WHITE, &text);
            // Sample every 22.5-degree point along top-left corner arc of focus ring
            // Center of top-left corner is (40, 38) with outer radius 22, inner radius 20 -> midline r = 21
            let cx = 20.0 + 18.0;
            let cy = 20.0 + 18.0;
            let r_mid = 18.0 + 2.0 + 1.0;
            for step in 1..=5 {
                let theta = std::f32::consts::FRAC_PI_2 * (step as f32 / 6.0);
                let px_x = ((cx - r_mid * theta.cos()) * scale).floor() as u16;
                let px_y = ((cy - r_mid * theta.sin()) * scale).floor() as u16;
                let c = at(&pr, px_x, px_y);
                assert!(
                    c.b > 180 && c.b.saturating_sub(c.r) > 90,
                    "expected continuous blue focus ring at scale={scale} step={step} ({px_x},{px_y}), got {c:?}"
                );
            }
            // Check 1px pill border midline along top-left corner arc (r = 18 - 0.5 = 17.5)
            let b_mid = 17.5_f32;
            for step in 1..=5 {
                let theta = std::f32::consts::FRAC_PI_2 * (step as f32 / 6.0);
                let px_x = ((cx - b_mid * theta.cos()) * scale).floor() as u16;
                let px_y = ((cy - b_mid * theta.sin()) * scale).floor() as u16;
                let c = at(&pr, px_x, px_y);
                assert!(
                    c.r > 150 && c.r.saturating_sub(c.b) > 70,
                    "expected continuous red pill border at scale={scale} step={step} ({px_x},{px_y}), got {c:?}"
                );
            }
        }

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

    #[test]
    fn paint_cache_hit_on_identical_frame() {
        let mut text = TextEngine::new();
        let style = TextStyle {
            size: 16.0,
            color: Color::rgb(0.1, 0.2, 0.3),
            ..TextStyle::default()
        };
        let run = text.register_run("Hello cache", &style);
        let _ = text.measure_run(run, None);
        let cmds = vec![
            quad(
                Rect {
                    x: 4.0,
                    y: 4.0,
                    width: 80.0,
                    height: 30.0,
                },
                Color::rgb(0.9, 0.9, 0.9),
            ),
            Command::Glyphs(Glyphs {
                run,
                x: 8.0,
                y: 8.0,
                opacity: 1.0,
            }),
        ];

        let mut p = Painter::new(120, 60);
        p.draw(&cmds, WHITE, &text);
        assert_eq!(p.cache_hits(), 0);
        assert_eq!(p.last_dirty_rects(), 1);
        assert_eq!(p.last_damage_rect(), Some((0, 0, 120, 60)));
        let snap = p.pixels().to_vec();

        p.draw(&cmds, WHITE, &text);
        assert_eq!(p.cache_hits(), 1);
        assert_eq!(p.last_dirty_rects(), 0);
        assert_eq!(p.last_damage_rect(), None);
        assert_eq!(p.pixels(), snap.as_slice());

        // Also works via the PaintBackend trait.
        fn paint_via_backend<B: PaintBackend>(b: &mut B, cmds: &[Command], text: &TextEngine) {
            b.draw(cmds, WHITE, text);
        }
        paint_via_backend(&mut p, &cmds, &text);
        assert_eq!(p.cache_hits(), 2);
    }

    #[test]
    fn dirty_rect_caret_blink_matches_full_frame_pixels() {
        let mut text = TextEngine::new();
        let style = TextStyle {
            size: 14.0,
            color: Color::rgb(0.9, 0.95, 1.0),
            ..TextStyle::default()
        };
        let run = text.register_run("zenafx-terminal prompt >", &style);
        let _ = text.measure_run(run, None);

        let bg_quad = quad(
            Rect {
                x: 0.0,
                y: 0.0,
                width: 320.0,
                height: 240.0,
            },
            Color::rgb(0.05, 0.06, 0.08),
        );
        let text_cmd = Command::Glyphs(Glyphs {
            run,
            x: 16.0,
            y: 20.0,
            opacity: 1.0,
        });
        let caret = quad(
            Rect {
                x: 210.0,
                y: 20.0,
                width: 8.0,
                height: 16.0,
            },
            Color::rgb(0.3, 0.8, 0.5),
        );

        let frame_without_caret = vec![bg_quad.clone(), text_cmd.clone()];
        let frame_with_caret = vec![bg_quad, text_cmd, caret];

        let mut inc = Painter::new(320, 240);
        inc.draw(&frame_with_caret, WHITE, &text);
        assert_eq!(inc.last_damage_rect(), Some((0, 0, 320, 240)));
        inc.draw(&frame_without_caret, WHITE, &text);
        assert_eq!(inc.last_dirty_rects(), 1);
        let dmg = inc.last_damage_rect().expect("sub-rect damage on caret blink");
        assert!(dmg.2 < 320 && dmg.3 < 240, "expected sub-rect damage, got {dmg:?}");

        let mut fresh = Painter::new(320, 240);
        fresh.draw(&frame_without_caret, WHITE, &text);
        assert_eq!(inc.pixels(), fresh.pixels());

        // Now blink caret back ON: insertion via lookahead diff should only
        // rasterize the single caret tile and match a fresh full render.
        inc.draw(&frame_with_caret, WHITE, &text);
        assert_eq!(inc.last_dirty_rects(), 1);
        let mut fresh_on = Painter::new(320, 240);
        fresh_on.draw(&frame_with_caret, WHITE, &text);
        assert_eq!(inc.pixels(), fresh_on.pixels());
    }

    #[test]
    fn scroll_blit_and_newly_exposed_band_matches_full_frame_pixels() {
        let mut text = TextEngine::new();
        let style = TextStyle {
            size: 14.0,
            color: Color::rgb(0.9, 0.9, 0.95),
            ..TextStyle::default()
        };
        let mut runs = Vec::new();
        for i in 0..10 {
            let r = text.register_run(&format!("row #{i:02} ls -la /local"), &style);
            let _ = text.measure_run(r, None);
            runs.push(r);
        }

        let clip_rect = Rect {
            x: 10.0,
            y: 20.0,
            width: 280.0,
            height: 120.0,
        };
        let build_scene = |scroll_y: f32| -> Vec<Command> {
            let mut cmds = vec![quad(
                Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 300.0,
                    height: 180.0,
                },
                Color::rgb(0.08, 0.09, 0.12),
            )];
            cmds.push(Command::PushClip(ClipRect::rect(clip_rect)));
            for (idx, &r) in runs.iter().enumerate() {
                let y = clip_rect.y + (idx as f32) * 18.0 - scroll_y;
                cmds.push(quad(
                    Rect {
                        x: clip_rect.x + 2.0,
                        y,
                        width: 4.0,
                        height: 16.0,
                    },
                    Color::rgb(0.2, 0.5, 0.8),
                ));
                cmds.push(Command::Glyphs(Glyphs {
                    run: r,
                    x: clip_rect.x + 10.0,
                    y,
                    opacity: 1.0,
                }));
            }
            cmds.push(Command::PopClip);
            cmds
        };

        let f0 = build_scene(0.0);
        let f1 = build_scene(18.0);

        let mut inc = Painter::new(300, 180);
        inc.draw(&f0, WHITE, &text);
        inc.draw(&f1, WHITE, &text);

        let mut fresh = Painter::new(300, 180);
        fresh.draw(&f1, WHITE, &text);
        assert_eq!(inc.pixels(), fresh.pixels());
    }

    #[test]
    fn hidpi_scale_transforms_quads_clips_glyphs_vectors_images_and_tiles() {
        use crate::types::PaintedVectorLayer;
        let mut text = TextEngine::new();
        let run = text.register_run(
            "HiDPI",
            &TextStyle {
                color: Color::rgb(0.1, 0.1, 0.1),
                ..TextStyle::default()
            },
        );
        let _ = text.measure_run(run, None);

        // Build a 1x1 solid green pixmap for ImageCmd scaling check.
        let mut img_pm = Pixmap::new(2, 2);
        for px in img_pm.data_mut() {
            *px = PremulRgba8 {
                r: 0,
                g: 200,
                b: 0,
                a: 255,
            };
        }
        let img_arc = Arc::new(img_pm);

        let mut path = BezPath::new();
        path.move_to(Point::new(0.0, 0.0));
        path.line_to(Point::new(10.0, 0.0));
        path.line_to(Point::new(10.0, 10.0));
        path.close_path();

        let cmds_frame = |qx: f32| -> Vec<Command> {
            vec![
                quad(
                    Rect {
                        x: qx,
                        y: 10.0,
                        width: 20.0,
                        height: 20.0,
                    },
                    Color::rgb(0.0, 0.0, 1.0),
                ),
                Command::PushClip(ClipRect::rect(Rect {
                    x: 40.0,
                    y: 10.0,
                    width: 30.0,
                    height: 30.0,
                })),
                Command::Image(ImageCmd {
                    image: 1,
                    pixmap: Arc::clone(&img_arc),
                    bounds: Rect {
                        x: 40.0,
                        y: 10.0,
                        width: 40.0,
                        height: 40.0,
                    },
                    fit: ImageFit::Fill,
                    opacity: 1.0,
                    corner_radius: 0.0,
                    corner_radii: None,
                }),
                Command::PopClip,
                Command::Vector(VectorCmd {
                    bounds: Rect {
                        x: 90.0,
                        y: 10.0,
                        width: 20.0,
                        height: 20.0,
                    },
                    view_box: Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 10.0,
                        height: 10.0,
                    },
                    color: Color::rgb(1.0, 0.0, 0.0),
                    opacity: 1.0,
                    layers: vec![PaintedVectorLayer {
                        path: Arc::new(path.clone()),
                        fill: Some(VectorPaint::CurrentColor(1.0)),
                        stroke: None,
                        fill_rule: FillRule::NonZero,
                    }],
                }),
                Command::Glyphs(Glyphs {
                    run,
                    x: 10.0,
                    y: 50.0,
                    opacity: 1.0,
                }),
            ]
        };

        // Logical 150x100 rendered at scale 2.0 -> 300x200 physical buffer.
        let mut p = Painter::new(300, 200);
        p.set_scale(2.0);
        let f0 = cmds_frame(5.0);
        p.draw(&f0, WHITE, &text);

        // Logical quad at (5..25, 10..30) covers physical (10..50, 20..60).
        let q_in = at(&p, 45, 55);
        assert_eq!((q_in.r, q_in.g, q_in.b), (0, 0, 255));
        let q_out = at(&p, 55, 55);
        assert_eq!((q_out.r, q_out.g, q_out.b), (255, 255, 255));

        // Clipped green image at logical (40..70, 10..40) covers physical (80..140, 20..80),
        // clipped outside x=70 logical (x=140 physical).
        let img_in = at(&p, 100, 40);
        assert_eq!((img_in.r, img_in.g, img_in.b), (0, 200, 0));
        let img_clipped = at(&p, 150, 40);
        assert_eq!((img_clipped.r, img_clipped.g, img_clipped.b), (255, 255, 255));

        // Vector triangle upper-right at logical (108, 12) -> physical (216, 24).
        let vec_in = at(&p, 216, 24);
        assert_eq!((vec_in.r, vec_in.g, vec_in.b), (255, 0, 0));

        // Glyphs painted at logical (10, 50) -> dark pixels exist in physical (20..120, 100..140).
        let has_ink = (100..140).any(|py| {
            (20..120).any(|px| {
                let c = at(&p, px, py);
                c.r < 200
            })
        });
        assert!(has_ink, "glyphs should rasterize at 2x physical coords");

        // Incremental tile damage at scale 2.0 must match a fresh full draw pixel-for-pixel.
        let f1 = cmds_frame(8.0);
        p.draw(&f1, WHITE, &text);
        assert!(p.last_dirty_rects() > 0);

        let mut fresh = Painter::new(300, 200);
        fresh.set_scale(2.0);
        fresh.draw(&f1, WHITE, &text);
        assert_eq!(p.pixels(), fresh.pixels());
    }

    #[test]
    fn crop_and_encode_png_preserves_region_pixels() {
        let text = TextEngine::new();
        let target = Rect {
            x: 20.0,
            y: 12.0,
            width: 32.0,
            height: 24.0,
        };
        let cmds = vec![
            quad(
                Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 80.0,
                    height: 60.0,
                },
                Color::rgb(0.1, 0.1, 0.1),
            ),
            quad(target, Color::rgb(0.2, 0.7, 0.9)),
        ];
        let mut p = Painter::new(80, 60);
        p.draw(&cmds, WHITE, &text);
        let png_bytes = p.to_png(Some(target), 1.0).expect("encode cropped png");
        let img = image::load_from_memory(&png_bytes).expect("decode png").to_rgba8();
        assert_eq!((img.width(), img.height()), (32, 24));
        let px = img.get_pixel(16, 12).0;
        assert!(px[2] > 200 && px[1] > 160 && px[0] < 70, "unexpected crop pixel: {px:?}");

        let mut hidpi = Painter::new(160, 120);
        hidpi.set_scale(2.0);
        hidpi.draw(&cmds, WHITE, &text);
        let hidpi_bytes = hidpi
            .to_png(Some(target), 2.0)
            .expect("encode 2x cropped png");
        let hidpi_img = image::load_from_memory(&hidpi_bytes)
            .expect("decode 2x png")
            .to_rgba8();
        assert_eq!((hidpi_img.width(), hidpi_img.height()), (64, 48));
        // Check corners as well as center to confirm 2x rasterization filled the full crop.
        for (cx, cy) in [(2, 2), (32, 24), (61, 45)] {
            let hp = hidpi_img.get_pixel(cx, cy).0;
            assert!(
                hp[2] > 200 && hp[1] > 160 && hp[0] < 70,
                "unexpected 2x crop pixel at ({cx}, {cy}): {hp:?}"
            );
        }
    }

    #[test]
    fn subtree_scale_transform_paints_crisp_scaled_quad_glyphs_and_tiles() {
        let mut text = TextEngine::new();
        let run = text.register_run(
            "Zoom",
            &TextStyle {
                color: Color::rgb(0.0, 0.0, 0.0),
                size: 14.0,
                ..TextStyle::default()
            },
        );
        let _ = text.measure_run(run, None);

        // Box designed at 1x (20, 10, 30x20), scaled 2.0 around (20, 10) -> visual (20..80, 10..50).
        let xf = ScaleTransform::identity().compose_local(20.0, 10.0, 2.0);
        let frame = |fill: Color| -> Vec<Command> {
            vec![
                Command::PushTransform(xf),
                Command::Quad(Quad::plain(
                    Rect {
                        x: 20.0,
                        y: 10.0,
                        width: 30.0,
                        height: 20.0,
                    },
                    fill,
                )),
                Command::Glyphs(Glyphs {
                    run,
                    x: 22.0,
                    y: 12.0,
                    opacity: 1.0,
                }),
                Command::PopTransform,
            ]
        };

        let mut p = Painter::new(140, 100);
        p.draw(&frame(Color::rgb(0.1, 0.5, 0.9)), WHITE, &text);
        // Inside scaled box (x=70 > unscaled 50, y=42 > unscaled 30).
        let inside = at(&p, 70, 42);
        assert!(inside.b > 200 && inside.r < 50, "expected scaled quad at (70,42): {inside:?}");
        let outside = at(&p, 85, 42);
        assert_eq!((outside.r, outside.g, outside.b), (255, 255, 255));

        // Incremental tile damage must track scaled bounds and match full frame pixels.
        let updated = frame(Color::rgb(0.9, 0.2, 0.2));
        p.draw(&updated, WHITE, &text);
        let mut fresh = Painter::new(140, 100);
        fresh.draw(&updated, WHITE, &text);
        assert_eq!(p.pixels(), fresh.pixels());
    }

    #[test]
    fn rounded_borders_and_outlines_corner_parity_1x_and_2x() {
        let text = TextEngine::new();
        let assert_corner_matches_edge =
            |p: &Painter, edge_px: (u16, u16), corner_x: std::ops::Range<u16>, corner_y: std::ops::Range<u16>, label: &str| {
                let edge_delta = 255 - at(p, edge_px.0, edge_px.1).r;
                assert!(edge_delta > 0, "{label}: expected painted edge pixel, got 0");
                let mut corner_max = 0u8;
                let mut arc_hits = 0u32;
                for y in corner_y {
                    for x in corner_x.clone() {
                        let d = 255 - at(p, x, y).r;
                        corner_max = corner_max.max(d);
                        if d >= edge_delta / 2 {
                            arc_hits += 1;
                        }
                    }
                }
                assert!(
                    corner_max <= edge_delta + 1 && corner_max >= edge_delta - 2,
                    "{label}: corner peak {corner_max} diverged from edge {edge_delta}"
                );
                assert!(arc_hits >= 3, "{label}: expected continuous corner arc pixels, got {arc_hits}");
            };

        // 1. 44x22, borderWidth: 1.0, cornerRadius: 4.0 (ring-only + translucent chip) at 1x & 2x.
        let mut ring = Quad::plain(
            Rect {
                x: 10.0,
                y: 10.0,
                width: 44.0,
                height: 22.0,
            },
            Color::rgba(0.2, 0.4, 0.9, 0.15),
        );
        ring.background = None;
        ring.border_color = Some(Color::rgba(0.0, 0.0, 0.0, 0.5));
        ring.border_width = 1.0;
        ring.corner_radius = 4.0;

        let mut p1 = Painter::new(80, 50);
        p1.draw(&[Command::Quad(ring.clone())], WHITE, &text);
        assert_corner_matches_edge(&p1, (30, 10), 10..15, 10..15, "1x 44x22 r=4 bw=1 ring");

        let mut p2 = Painter::new(140, 90);
        p2.set_scale(2.0);
        p2.draw(&[Command::Quad(ring.clone())], WHITE, &text);
        assert_corner_matches_edge(&p2, (60, 20), 20..28, 20..28, "2x 44x22 r=4 bw=1 ring");

        let mut chip = ring;
        chip.background = Some(Color::rgba(0.2, 0.4, 0.9, 0.15));
        chip.border_color = Some(Color::rgba(0.2, 0.4, 0.9, 0.5));
        let mut p_chip = Painter::new(140, 90);
        p_chip.set_scale(2.0);
        p_chip.draw(&[Command::Quad(chip)], WHITE, &text);
        assert_corner_matches_edge(&p_chip, (60, 20), 20..28, 20..28, "2x 44x22 r=4 bw=1 chip");

        // 2. 80x34, borderWidth: 1.0, cornerRadius: 6.0 + focus outline (2.0w / 2.0 offset) at 1x & 2x.
        let mut btn = Quad::plain(
            Rect {
                x: 10.0,
                y: 10.0,
                width: 80.0,
                height: 34.0,
            },
            Color::rgb(0.95, 0.96, 0.98),
        );
        btn.border_color = Some(Color::rgb(0.7, 0.75, 0.82));
        btn.border_width = 1.0;
        btn.corner_radius = 6.0;
        btn.outline = Some(crate::types::Outline {
            width: 2.0,
            offset: 2.0,
            color: Color::rgb(0.15, 0.4, 0.9),
        });

        let mut p_btn_1x = Painter::new(120, 60);
        p_btn_1x.draw(&[Command::Quad(btn.clone())], WHITE, &text);
        assert_corner_matches_edge(&p_btn_1x, (40, 6), 6..16, 6..16, "1x 80x34 r=6 outline");

        let mut p_btn_2x = Painter::new(220, 120);
        p_btn_2x.set_scale(2.0);
        p_btn_2x.draw(&[Command::Quad(btn)], WHITE, &text);
        assert_corner_matches_edge(&p_btn_2x, (80, 14), 12..28, 12..28, "2x 80x34 r=6 outline");

        // 3. 80x34, cornerRadius: 6.0 per-side borders (uniform color & multi-color) at 2x
        // must paint full rounded corners rather than clipping them at tight (l, t) corners.
        let mut ps = Quad::plain(
            Rect {
                x: 10.0,
                y: 10.0,
                width: 80.0,
                height: 34.0,
            },
            Color::rgb(0.95, 0.96, 0.98),
        );
        ps.border_widths = Some(Edges {
            top: 1.0,
            right: 1.0,
            bottom: 2.0,
            left: 1.0,
        });
        ps.border_color = Some(Color::rgba(0.0, 0.0, 0.0, 0.5));
        ps.corner_radius = 6.0;

        let mut p_ps_uni = Painter::new(220, 120);
        p_ps_uni.set_scale(2.0);
        p_ps_uni.draw(&[Command::Quad(ps.clone())], WHITE, &text);
        assert_corner_matches_edge(&p_ps_uni, (80, 20), 20..32, 20..32, "2x 80x34 r=6 per-side same color");

        ps.border_colors = Some(BorderColors {
            top: Some(Color::rgba(0.0, 0.0, 0.0, 0.5)),
            right: Some(Color::rgba(0.0, 0.0, 0.0, 0.5)),
            bottom: Some(Color::rgba(0.0, 0.0, 0.0, 0.8)),
            left: Some(Color::rgba(0.0, 0.0, 0.0, 0.5)),
        });
        let mut p_ps_multi = Painter::new(220, 120);
        p_ps_multi.set_scale(2.0);
        p_ps_multi.draw(&[Command::Quad(ps)], WHITE, &text);
        assert_corner_matches_edge(&p_ps_multi, (80, 20), 20..32, 20..32, "2x 80x34 r=6 per-side multi color");

        // Top-only border on a rounded top tab (r=6, t=2, l/r/b=0) paints curved left/right caps.
        let mut top_only = Quad::plain(
            Rect {
                x: 10.0,
                y: 10.0,
                width: 80.0,
                height: 34.0,
            },
            Color::rgb(1.0, 1.0, 1.0),
        );
        top_only.border_widths = Some(Edges {
            top: 2.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        });
        top_only.border_colors = Some(BorderColors {
            top: Some(Color::rgb(0.1, 0.4, 0.9)),
            right: None,
            bottom: None,
            left: None,
        });
        top_only.corner_radii = Some(Corners {
            top_left: 6.0,
            top_right: 6.0,
            bottom_right: 0.0,
            bottom_left: 0.0,
        });
        let mut p_top_only = Painter::new(220, 120);
        p_top_only.set_scale(2.0);
        p_top_only.draw(&[Command::Quad(top_only)], WHITE, &text);
        // Straight top border occupies y_2x = 20..24; curved corner caps extend down to y_2x = 32.
        let has_left_cap = (25..31).any(|y| {
            (20..30).any(|x| {
                let c = at(&p_top_only, x, y);
                c.b > 200 && c.r < 60
            })
        });
        assert!(
            has_left_cap,
            "2x top-only rounded border missing curved left cap below straight top edge"
        );
    }

    #[test]
    fn explicit_scroll_blit_handles_2x_half_pixel_deltas_and_nested_clips_pixel_exact() {
        let text = TextEngine::new();
        let clip_rect = Rect {
            x: 10.0,
            y: 10.0,
            width: 180.0,
            height: 180.0,
        };
        let make_cmds = |scroll_y: f32| -> Vec<Command> {
            let mut cmds = vec![
                Command::Quad(Quad::plain(clip_rect, WHITE)),
                Command::PushClip(ClipRect::rect(clip_rect)),
            ];
            for i in 0..8 {
                let y = 14.0 + i as f32 * 30.0 - scroll_y;
                if i == 3 {
                    // Simulate a nested rounded box (like a Markdown table/code block)
                    // that fragments the scroll clip into multiple PushClip regions.
                    let sub = Rect {
                        x: 20.0,
                        y,
                        width: 150.0,
                        height: 22.0,
                    };
                    cmds.push(Command::PopClip);
                    cmds.push(Command::PushClip(ClipRect {
                        rect: intersect_rect(&clip_rect, &sub),
                        radii: Corners::all(4.0),
                    }));
                    cmds.push(Command::Quad(Quad::plain(sub, Color::rgb(0.2, 0.4, 0.8))));
                    cmds.push(Command::PopClip);
                    cmds.push(Command::PushClip(ClipRect::rect(clip_rect)));
                } else {
                    cmds.push(Command::Quad(Quad::plain(
                        Rect {
                            x: 20.0,
                            y,
                            width: 150.0,
                            height: 20.0,
                        },
                        Color::rgb(0.15 * (i as f32 % 5.0), 0.3, 0.5),
                    )));
                }
            }
            cmds.push(Command::PopClip);
            // Overlay scrollbar thumb painted outside the scroll clip on top of content.
            cmds.push(Command::Quad(Quad::plain(
                Rect {
                    x: 181.0,
                    y: 13.0 + scroll_y * 0.4,
                    width: 6.0,
                    height: 60.0,
                },
                Color::rgba(0.0, 0.0, 0.0, 0.3),
            )));
            cmds
        };

        let mut inc = Painter::new(400, 400);
        inc.set_scale(2.0);
        inc.draw(&make_cmds(0.0), WHITE, &text);

        // Scroll by fractional 4.5 logical px (exact 9 physical px at 2x Retina).
        let cmds_next = make_cmds(4.5);
        let blits = [ScrollBlit {
            node_id: 0,
            clip: clip_rect,
            dx: 0.0,
            dy: -4.5,
        }];
        let _ = inc.draw_with_damage_timed(&cmds_next, WHITE, &text, &[], &blits);
        assert_eq!(inc.last_scroll_blits(), 1, "explicit 2x .5 scroll should blit");

        let mut fresh = Painter::new(400, 400);
        fresh.set_scale(2.0);
        fresh.draw(&cmds_next, WHITE, &text);
        assert_eq!(
            inc.pixels(),
            fresh.pixels(),
            "explicit scroll-blit pixels must match full-frame render"
        );

        // Repeated scroll ticks should stabilize inside the bounded tile pool
        // instead of reallocating scratch pixmaps on every step.
        for step in 2..=20 {
            let y = step as f32 * 4.5;
            let cmds_step = make_cmds(y);
            let _ = inc.draw_with_damage_timed(&cmds_step, WHITE, &text, &[], &blits);
            assert_eq!(inc.last_scroll_blits(), 1);
        }
        assert!(
            inc.total_tile_reallocs() <= TILE_POOL_CAP as u64,
            "tile pool should stay bounded at <= {TILE_POOL_CAP} allocations across 20 scroll ticks, got {}",
            inc.total_tile_reallocs()
        );
    }
}
