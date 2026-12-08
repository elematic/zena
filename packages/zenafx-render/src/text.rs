//! `zenafx:host/text`: shaped runs, kept by id.
//!
//! Text is registered, not passed per frame. `register_run` shapes a string
//! under a style and returns an id; the id stands for that run through
//! measurement, painting and hit testing until `release_run`. A glyph run in
//! a display list is then an id and a position, not a string and a font.
//!
//! The engine is [`parley`], which brings `fontique` for font enumeration,
//! `harfrust` for shaping and `skrifa` for outlines.

use std::borrow::Cow;

use parley::fontique::Blob;
use parley::{
    Affinity, Alignment, AlignmentOptions, BoundingBox, Cursor, FontContext, FontFamily,
    FontFamilyName, FontStyle, FontWeight, GenericFamily, Layout, LayoutContext, LineHeight,
    Selection, StyleProperty,
};

use super::types::{
    Color, Flow, Measured, Rect, TextAlign, TextDecoration, TextMetrics, TextOverflow, TextSpan,
    TextStyle, WhiteSpace,
};

/// One stretch of a run's content, in one style.
#[derive(Clone)]
struct Part {
    /// Where the stretch starts in the run's content, in UTF-8 bytes. It ends
    /// where the next one starts.
    start: usize,
    style: TextStyle,
}

/// Visual paint attributes carried per `parley` brush ID.
#[derive(Copy, Clone, Debug)]
struct BrushPaint {
    color: Color,
    underline: bool,
    strikethrough: bool,
}

/// A registered run: the source text, the styles it was shaped under, and
/// the parley layout, broken at whatever width it was last measured or
/// painted at.
///
/// A run has one part for a text node by itself, and one for each text node
/// of a flow container, whose texts are joined and laid out as one.
pub struct Run {
    content: String,
    /// At least one, in the order of the content.
    parts: Vec<Part>,
    /// Optional single-node inline style spans shaped into the same `Layout`.
    spans: Vec<TextSpan>,
    /// Paint attributes indexed by `parley` glyph run `brush` id.
    brushes: Vec<BrushPaint>,
    flow: Flow,
    /// Each glyph is marked with its brush index, which is how the painter
    /// knows its colour and decorations.
    layout: Layout<u32>,
    /// The `max_advance` the layout currently reflects. `None` means it was
    /// broken unconstrained.
    broken_at: Option<f32>,
    /// Cached ellipsized layout when `text_overflow == TextOverflow::Ellipsis`
    /// and the text overflows `ellipsized_at`.
    ellipsized: Option<Layout<u32>>,
    ellipsized_at: Option<f32>,
    /// Monotonic version bumped whenever this run's shaped/broken glyphs change.
    version: u64,
}

impl Run {
    pub fn content(&self) -> &str {
        &self.content
    }

    /// The style of the run's first part, which is its only one for a text
    /// node by itself.
    pub fn style(&self) -> &TextStyle {
        &self.parts[0].style
    }

    /// The colour of the glyphs marked with `brush`.
    pub fn color_of(&self, brush: u32) -> Color {
        let idx = (brush as usize).min(self.brushes.len().saturating_sub(1));
        self.brushes
            .get(idx)
            .map_or(self.parts[0].style.color, |b| b.color)
    }

    /// The text decoration of the glyphs marked with `brush`.
    pub fn decoration_of(&self, brush: u32) -> TextDecoration {
        let (u, s) = self.decorations_of(brush);
        if s {
            TextDecoration::LineThrough
        } else if u {
            TextDecoration::Underline
        } else {
            TextDecoration::None
        }
    }

    /// Whether the glyphs marked with `brush` have underline and/or strikethrough.
    pub fn decorations_of(&self, brush: u32) -> (bool, bool) {
        let idx = (brush as usize).min(self.brushes.len().saturating_sub(1));
        self.brushes.get(idx).map_or_else(
            || {
                let d = self.parts[0].style.decoration;
                (
                    d == TextDecoration::Underline,
                    d == TextDecoration::LineThrough,
                )
            },
            |b| (b.underline, b.strikethrough),
        )
    }

    pub fn layout(&self) -> &Layout<u32> {
        &self.layout
    }

    /// The layout to rasterize: the ellipsized layout if active, otherwise
    /// the full broken layout.
    pub fn paint_layout(&self) -> &Layout<u32> {
        self.ellipsized.as_ref().unwrap_or(&self.layout)
    }

    pub fn is_ellipsized(&self) -> bool {
        self.ellipsized.is_some()
    }
}

/// The run table and the font database behind it.
///
/// One of these is shared by the whole process: `FontContext` owns the font
/// collection, and building it is the expensive part.
pub struct TextEngine {
    font_cx: FontContext,
    layout_cx: LayoutContext<u32>,
    /// Slot `i` holds run id `i as u32`. Released slots hold `None` and are
    /// reused, so ids stay small and dense.
    runs: Vec<Option<Run>>,
    free: Vec<u32>,
    /// Physical pixels per logical pixel, applied when shaping.
    scale: f32,
    next_version: u64,
}

impl Default for TextEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TextEngine {
    pub fn new() -> Self {
        Self {
            font_cx: FontContext::new(),
            layout_cx: LayoutContext::new(),
            runs: Vec::new(),
            free: Vec::new(),
            scale: 1.0,
            next_version: 1,
        }
    }

    fn bump_version(&mut self) -> u64 {
        let v = self.next_version;
        self.next_version = self.next_version.wrapping_add(1).max(1);
        v
    }

    /// Monotonic version of `id`'s currently shaped/broken layout (`0` if absent).
    pub fn run_version(&self, id: u32) -> u64 {
        self.get(id).map_or(0, |r| r.version)
    }

    /// Create a text engine pre-loaded with a bundled font.
    pub fn with_font(bytes: Vec<u8>) -> Self {
        let mut engine = Self::new();
        engine.register_font(bytes);
        engine
    }

    /// Register raw TTF/OTF font bytes with the font collection and wire its
    /// families into the CSS generic fallback families (`system-ui`,
    /// `sans-serif`, `serif`, `monospace`).
    ///
    /// Needed on platforms without OS font discovery (such as `wasm32`), and
    /// useful anywhere an application wants deterministic font metrics.
    /// Returns the number of font faces registered.
    pub fn register_font(&mut self, bytes: Vec<u8>) -> usize {
        let registered = self
            .font_cx
            .collection
            .register_fonts(Blob::from(bytes), None);
        let faces: usize = registered.iter().map(|(_, fonts)| fonts.len()).sum();
        let families: Vec<_> = registered.iter().map(|(id, _)| *id).collect();
        if !families.is_empty() {
            for generic in [
                GenericFamily::SystemUi,
                GenericFamily::SansSerif,
                GenericFamily::UiSansSerif,
                GenericFamily::Serif,
                GenericFamily::Monospace,
                GenericFamily::UiMonospace,
            ] {
                self.font_cx
                    .collection
                    .append_generic_families(generic, families.iter().copied());
            }
            self.reshape_all();
        }
        faces
    }

    /// Register raw TTF/OTF font bytes specifically for `monospace` and
    /// `ui-monospace` generic families, taking priority over any previously
    /// registered proportional fallback fonts while keeping them as fallback
    /// for missing glyphs.
    pub fn register_monospace_font(&mut self, bytes: Vec<u8>) -> usize {
        let registered = self
            .font_cx
            .collection
            .register_fonts(Blob::from(bytes), None);
        let faces: usize = registered.iter().map(|(_, fonts)| fonts.len()).sum();
        let families: Vec<_> = registered.iter().map(|(id, _)| *id).collect();
        if !families.is_empty() {
            for generic in [GenericFamily::Monospace, GenericFamily::UiMonospace] {
                let existing: Vec<_> = self
                    .font_cx
                    .collection
                    .generic_families(generic)
                    .filter(|id| !families.contains(id))
                    .collect();
                self.font_cx.collection.set_generic_families(
                    generic,
                    families.iter().copied().chain(existing),
                );
            }
            self.reshape_all();
        }
        faces
    }

    fn reshape_all(&mut self) {
        let mut ver = self.next_version;
        for slot in self.runs.iter_mut().flatten() {
            let (layout, brushes) = shape(
                &mut self.font_cx,
                &mut self.layout_cx,
                &slot.content,
                &slot.parts,
                &slot.spans,
                &slot.flow,
                self.scale,
            );
            slot.layout = layout;
            slot.brushes = brushes;
            slot.broken_at = Some(f32::NAN);
            slot.ellipsized = None;
            slot.ellipsized_at = None;
            slot.version = ver;
            ver = ver.wrapping_add(1).max(1);
        }
        self.next_version = ver;
    }

    /// Set the scale factor new and re-shaped runs are built at. Existing
    /// runs are reshaped lazily, the next time they are measured.
    pub fn set_scale(&mut self, scale: f32) {
        if scale != self.scale {
            self.scale = scale;
            self.reshape_all();
        }
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Shape `content` under `style` and keep it. The id is valid until
    /// [`TextEngine::release_run`].
    pub fn register_run(&mut self, content: &str, style: &TextStyle) -> u32 {
        self.register_parts_with_spans(&[(content, style)], &Flow::default(), &[])
    }

    /// Shape `content` under `style` plus single-node inline style spans.
    pub fn register_run_with_spans(
        &mut self,
        content: &str,
        style: &TextStyle,
        spans: &[TextSpan],
    ) -> u32 {
        self.register_parts_with_spans(&[(content, style)], &Flow::default(), spans)
    }

    /// Shape several texts as one, each in its own style, and keep the
    /// result: the texts of a flow container, in the order they are read.
    /// `parts` has at least one text. The id is valid until
    /// [`TextEngine::release_run`].
    ///
    /// The texts are joined with nothing between them. Lines are broken
    /// across the whole, so a part can start on one line and end on the
    /// next, and a word that is half in one part and half in another is one
    /// word.
    pub fn register_parts(&mut self, parts: &[(&str, &TextStyle)], flow: &Flow) -> u32 {
        self.register_parts_with_spans(parts, flow, &[])
    }

    pub fn register_parts_with_spans(
        &mut self,
        parts: &[(&str, &TextStyle)],
        flow: &Flow,
        spans: &[TextSpan],
    ) -> u32 {
        let run = self.shaped(parts, spans, flow);
        match self.free.pop() {
            Some(id) => {
                self.runs[id as usize] = Some(run);
                id
            }
            None => {
                self.runs.push(Some(run));
                (self.runs.len() - 1) as u32
            }
        }
    }

    /// Reshape a run in place, keeping its id.
    pub fn update_run(&mut self, id: u32, content: &str, style: &TextStyle) {
        self.update_parts_with_spans(id, &[(content, style)], &Flow::default(), &[]);
    }

    /// Reshape a run in place with inline spans, keeping its id.
    pub fn update_run_with_spans(
        &mut self,
        id: u32,
        content: &str,
        style: &TextStyle,
        spans: &[TextSpan],
    ) {
        self.update_parts_with_spans(id, &[(content, style)], &Flow::default(), spans);
    }

    /// Reshape a run of several texts in place, keeping its id.
    pub fn update_parts(&mut self, id: u32, parts: &[(&str, &TextStyle)], flow: &Flow) {
        self.update_parts_with_spans(id, parts, flow, &[]);
    }

    pub fn update_parts_with_spans(
        &mut self,
        id: u32,
        parts: &[(&str, &TextStyle)],
        flow: &Flow,
        spans: &[TextSpan],
    ) {
        let run = self.shaped(parts, spans, flow);
        if let Some(slot) = self.runs.get_mut(id as usize).and_then(Option::as_mut) {
            *slot = run;
        }
    }

    /// Replace only the inline style spans on an existing run, keeping parts and id.
    pub fn set_run_spans(&mut self, id: u32, spans: &[TextSpan]) {
        let Some(slot) = self.runs.get_mut(id as usize).and_then(Option::as_mut) else {
            return;
        };
        if slot.spans == spans {
            return;
        }
        slot.spans = spans.to_vec();
        let (layout, brushes) = shape(
            &mut self.font_cx,
            &mut self.layout_cx,
            &slot.content,
            &slot.parts,
            &slot.spans,
            &slot.flow,
            self.scale,
        );
        slot.layout = layout;
        slot.brushes = brushes;
        slot.broken_at = Some(f32::NAN);
        slot.ellipsized = None;
        slot.ellipsized_at = None;
        let ver = self.bump_version();
        if let Some(slot) = self.runs.get_mut(id as usize).and_then(Option::as_mut) {
            slot.version = ver;
        }
    }

    /// Join `parts` and shape them. The result is not yet broken into lines.
    fn shaped(&mut self, parts: &[(&str, &TextStyle)], spans: &[TextSpan], flow: &Flow) -> Run {
        let version = self.bump_version();
        let mut content = String::new();
        let mut starts = Vec::with_capacity(parts.len().max(1));
        for (text, style) in parts {
            starts.push(Part {
                start: content.len(),
                style: (*style).clone(),
            });
            content.push_str(text);
        }
        if starts.is_empty() {
            starts.push(Part {
                start: 0,
                style: TextStyle::default(),
            });
        }
        let (layout, brushes) = shape(
            &mut self.font_cx,
            &mut self.layout_cx,
            &content,
            &starts,
            spans,
            flow,
            self.scale,
        );
        Run {
            content,
            parts: starts,
            spans: spans.to_vec(),
            brushes,
            flow: *flow,
            layout,
            // No break has been applied yet; NaN never equals a requested
            // width, so the first measure always breaks.
            broken_at: Some(f32::NAN),
            ellipsized: None,
            ellipsized_at: None,
            version,
        }
    }

    pub fn release_run(&mut self, id: u32) {
        if let Some(slot) = self.runs.get_mut(id as usize) {
            if slot.take().is_some() {
                self.free.push(id);
            }
        }
    }

    pub fn get(&self, id: u32) -> Option<&Run> {
        self.runs.get(id as usize).and_then(Option::as_ref)
    }

    /// Ensure `id` has broken lines before geometry queries (`caret`, `index_at`,
    /// `move_line`, `selection`). After a text update leaves `broken_at` as `NaN`,
    /// breaking at `fallback_width` avoids returning a degenerate zero-height rect
    /// at the top of the run before the next layout pass.
    pub fn ensure_broken(&mut self, id: u32, fallback_width: Option<f32>) {
        if let Some(run) = self.runs.get_mut(id as usize).and_then(Option::as_mut)
            && run.broken_at.is_some_and(f32::is_nan)
        {
            let _ = break_at(run, fallback_width);
        }
    }

    /// Break `id` at `available_width` and report what it occupies. `None`
    /// asks for the unconstrained size.
    ///
    /// This is the call taffy's measure closure makes mid-solve, so it has to
    /// be cheap when the width has not moved: re-breaking is skipped when the
    /// layout already reflects the requested width.
    pub fn measure_run(&mut self, id: u32, available_width: Option<f32>) -> Measured {
        let Some(run) = self.runs.get_mut(id as usize).and_then(Option::as_mut) else {
            return Measured {
                width: 0.0,
                height: 0.0,
                baseline: 0.0,
            };
        };
        let rebroke = break_at(run, available_width);
        let mut measured = measured_of(&run.layout);
        if run.style().white_space == WhiteSpace::NoWrap {
            // Ensure `Taffy`'s integer pixel rounding cannot round an
            // unconstrained `NoWrap` node narrower than `prepare_ellipsis`'s
            // `calculate_content_widths().max`, which would otherwise trigger
            // self-truncation at the text's own intrinsic width.
            let full_w = run.layout.calculate_content_widths().max;
            measured.width = measured.width.max(full_w).ceil();
        }
        if rebroke {
            let ver = self.bump_version();
            if let Some(run) = self.runs.get_mut(id as usize).and_then(Option::as_mut) {
                run.version = ver;
            }
        }
        measured
    }

    /// The width `id`'s layout is currently broken at, or `None` if it is
    /// unconstrained. This is what the layout pass last asked for.
    pub fn broken_at(&self, id: u32) -> Option<f32> {
        self.get(id).and_then(|r| r.broken_at)
    }

    /// The narrowest and widest this run can be: the width with every soft
    /// break taken, and with none taken.
    ///
    /// A solve asks for these when a box shrinks to fit, because the box's
    /// own width is then whatever the content settles on.
    pub fn content_widths(&self, id: u32) -> Option<(f32, f32)> {
        self.get(id).map(|r| {
            let w = r.layout.calculate_content_widths();
            if r.style().white_space == WhiteSpace::NoWrap {
                if r.style().text_overflow == TextOverflow::Ellipsis {
                    (0.0, w.max)
                } else {
                    (w.max, w.max)
                }
            } else {
                (w.min, w.max)
            }
        })
    }

    /// Prepare a cached ellipsized layout if `id` has `TextOverflow::Ellipsis`
    /// and its content exceeds `max_width`.
    pub fn prepare_ellipsis(&mut self, id: u32, max_width: f32) {
        let Some(run) = self.runs.get_mut(id as usize).and_then(Option::as_mut) else {
            return;
        };
        if run.style().text_overflow != TextOverflow::Ellipsis {
            run.ellipsized = None;
            run.ellipsized_at = None;
            return;
        }
        if run.ellipsized_at == Some(max_width) {
            return;
        }
        run.ellipsized_at = Some(max_width);
        let full_w = run.layout.calculate_content_widths().max;
        if full_w <= max_width + 0.5 || run.content.is_empty() {
            run.ellipsized = None;
            return;
        }
        if max_width <= 0.0 {
            let empty_parts = vec![Part {
                start: 0,
                style: run.parts[0].style.clone(),
            }];
            let (mut l, _) = shape(
                &mut self.font_cx,
                &mut self.layout_cx,
                "",
                &empty_parts,
                &[],
                &run.flow,
                self.scale,
            );
            l.break_all_lines(None);
            run.ellipsized = Some(l);
            return;
        }

        // Collect UTF-8 char boundaries for binary search.
        let mut boundaries: Vec<usize> = run.content.char_indices().map(|(i, _)| i).collect();
        boundaries.push(run.content.len());
        let align = alignment_of(run.flow.align);
        let flow = run.flow;
        let parts = run.parts.clone();
        let spans = run.spans.clone();
        let content = run.content.clone();
        let scale = self.scale;

        let build_candidate = |font_cx: &mut FontContext,
                               layout_cx: &mut LayoutContext<u32>,
                               byte_end: usize|
         -> Layout<u32> {
            let mut text_buf = String::with_capacity(byte_end + 3);
            text_buf.push_str(&content[..byte_end]);
            text_buf.push('…');
            let mut cand_parts: Vec<Part> = parts
                .iter()
                .filter(|p| p.start < byte_end)
                .cloned()
                .collect();
            if cand_parts.is_empty() {
                cand_parts.push(Part {
                    start: 0,
                    style: parts[0].style.clone(),
                });
            }
            let cand_spans: Vec<TextSpan> = spans
                .iter()
                .filter_map(|s| {
                    let st = (s.start as usize).min(byte_end);
                    let en = (s.end as usize).min(byte_end);
                    (st < en).then(|| TextSpan {
                        start: st as u32,
                        end: en as u32,
                        ..s.clone()
                    })
                })
                .collect();
            let (mut l, _) = shape(font_cx, layout_cx, &text_buf, &cand_parts, &cand_spans, &flow, scale);
            l.break_all_lines(None);
            l.align(align, AlignmentOptions::default());
            l
        };

        // Binary search the largest prefix index `boundaries[lo]` whose `prefix + "…"` fits in `max_width`.
        let mut lo = 0usize;
        let mut hi = boundaries.len() - 1;
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            let cand = build_candidate(&mut self.font_cx, &mut self.layout_cx, boundaries[mid]);
            if cand.width() <= max_width + 0.5 {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let final_layout = build_candidate(&mut self.font_cx, &mut self.layout_cx, boundaries[lo]);
        let ver = self.bump_version();
        if let Some(run) = self.runs.get_mut(id as usize).and_then(Option::as_mut) {
            run.ellipsized = Some(final_layout);
            run.version = ver;
        }
    }

    /// The place in `id`'s content nearest a point, in UTF-8 bytes from the
    /// start. The point is measured from the run's top left corner, and the
    /// run is as it was last broken into lines.
    ///
    /// The answer is always between two characters as a reader sees them. A
    /// point before the text gives 0 and one past it the content's length,
    /// so a pointer dragged out of a text field still says where its
    /// selection ends.
    pub fn index_at(&self, id: u32, x: f32, y: f32) -> u32 {
        match self.get(id) {
            Some(run) => Cursor::from_point(&run.layout, x, y).index() as u32,
            None => 0,
        }
    }

    /// The two ends of the word at `index`, a place in `id`'s content in
    /// UTF-8 bytes: what a second press there selects. Between two words it
    /// is the white space between them.
    pub fn word_at(&self, id: u32, index: u32) -> (u32, u32) {
        let Some(run) = self.get(id) else {
            return (0, 0);
        };
        // Parley finds a word from a point, so ask at the middle of the
        // caret the index has.
        let caret = cursor(&run.layout, index).geometry(&run.layout, 0.0);
        let (x, y) = (caret.x0 as f32 + 0.5, ((caret.y0 + caret.y1) / 2.0) as f32);
        let range = Selection::word_from_point(&run.layout, x, y).text_range();
        (range.start as u32, range.end as u32)
    }

    /// Where to draw a caret `width` wide at `index`, a place in `id`'s
    /// content in UTF-8 bytes. Measured from the run's top left corner.
    ///
    /// An index inside a character, or past the end, is moved to the nearest
    /// place a caret can be. A run with no content has a caret too, at its
    /// start and one line high.
    pub fn caret(&self, id: u32, index: u32, width: f32) -> Option<Rect> {
        let run = self.get(id)?;
        let at = cursor(&run.layout, index);
        Some(rect_of(at.geometry(&run.layout, width)))
    }

    /// Move `offset` vertically by `delta` visual lines, preserving `preferred_x`
    /// when supplied (or the caret's current x otherwise).
    pub fn move_line(
        &self,
        id: u32,
        offset: u32,
        delta: i32,
        preferred_x: Option<f32>,
    ) -> u32 {
        let Some(run) = self.get(id) else {
            return offset;
        };
        let line_count = run.layout.len();
        if line_count == 0 {
            return 0;
        }
        let cur = cursor(&run.layout, offset);
        let geom = cur.geometry(&run.layout, 0.0);
        let cur_y = ((geom.y0 + geom.y1) * 0.5) as f32;
        let mut cur_line = 0usize;
        let mut best_dist = f32::MAX;
        for (idx, line) in run.layout.lines().enumerate() {
            let m = line.metrics();
            let mid_y = m.baseline - m.ascent + m.line_height * 0.5;
            let dist = (mid_y - cur_y).abs();
            if dist < best_dist {
                best_dist = dist;
                cur_line = idx;
            }
        }
        let target_line = (cur_line as isize + delta as isize)
            .clamp(0, (line_count - 1) as isize) as usize;
        if target_line == cur_line && delta != 0 {
            return if delta < 0 {
                0
            } else {
                run.content.len() as u32
            };
        }
        let Some(line) = run.layout.get(target_line) else {
            return offset;
        };
        let m = line.metrics();
        let target_x = preferred_x.unwrap_or(geom.x0 as f32);
        let target_y = m.baseline - m.ascent + m.line_height * 0.5;
        Cursor::from_point(&run.layout, target_x, target_y).index() as u32
    }

    /// Word byte range surrounding `offset`.
    pub fn word_bounds(&self, id: u32, offset: u32) -> (u32, u32) {
        self.word_at(id, offset)
    }

    /// Real shaped font and first-line metrics for `id` in `1x` DIPs.
    pub fn text_metrics(&self, id: u32) -> Option<TextMetrics> {
        let run = self.get(id)?;
        let layout = run.paint_layout();
        let font_size = run.style().size.max(1.0);
        if let Some(line) = layout.get(0) {
            let lm = line.metrics();
            let mut run_metrics = None;
            for item in line.items() {
                if let parley::PositionedLayoutItem::GlyphRun(gr) = item {
                    run_metrics = Some(*gr.run().metrics());
                    break;
                }
            }
            let ascent = lm.ascent.max(0.0);
            let descent = lm.descent.max(0.0);
            let baseline = lm.baseline.max(0.0);
            let line_height = lm.line_height.max(ascent + descent);
            let fallback_ascent = if ascent > 0.0 { ascent } else { font_size * 0.8 };
            let (cap_height, x_height) = match run_metrics {
                Some(rm) => {
                    let ch = rm
                        .cap_height
                        .filter(|v| v.is_finite() && *v > 0.0)
                        .unwrap_or((rm.ascent * 0.90).max(font_size * 0.70));
                    let xh = rm
                        .x_height
                        .filter(|v| v.is_finite() && *v > 0.0)
                        .unwrap_or((rm.ascent * 0.68).max(font_size * 0.50));
                    (ch, xh)
                }
                None => (fallback_ascent * 0.90, fallback_ascent * 0.68),
            };
            Some(TextMetrics {
                width: layout.width(),
                height: layout.height(),
                baseline,
                ascent,
                descent,
                cap_height,
                x_height,
                line_height,
                first_line_x: lm.offset,
                first_line_y: (baseline - ascent).max(0.0),
            })
        } else {
            let ascent = font_size * 0.8;
            let descent = font_size * 0.2;
            Some(TextMetrics {
                width: layout.width(),
                height: layout.height().max(font_size),
                baseline: ascent,
                ascent,
                descent,
                cap_height: ascent * 0.90,
                x_height: ascent * 0.68,
                line_height: ascent + descent,
                first_line_x: 0.0,
                first_line_y: 0.0,
            })
        }
    }

    /// The boxes that cover `id`'s content between two places, one for each
    /// line the selection touches. Empty when the two are the same place.
    ///
    /// A line that was broken at a space has that space after its last
    /// glyph, and the box of a selection that goes on past the line covers
    /// it, so that a selected space shows.
    pub fn selection(&self, id: u32, anchor: u32, focus: u32) -> Vec<Rect> {
        self.covered(id, anchor, focus, true)
    }

    /// As [`Self::selection`], with each box ending where its line's last
    /// glyph does. This is what a span's fill covers: the space a line was
    /// broken at is not drawn, so a fill that ran over it would stick out
    /// past the word.
    pub fn glyph_boxes(&self, id: u32, start: u32, end: u32) -> Vec<Rect> {
        self.covered(id, start, end, false)
    }

    fn covered(&self, id: u32, anchor: u32, focus: u32, with_line_end_space: bool) -> Vec<Rect> {
        let Some(run) = self.get(id) else {
            return Vec::new();
        };
        let (sel_start, sel_end) = if anchor <= focus {
            (anchor as usize, focus as usize)
        } else {
            (focus as usize, anchor as usize)
        };
        if sel_start == sel_end {
            return Vec::new();
        }
        let (anchor_c, focus_c) = (cursor(&run.layout, anchor), cursor(&run.layout, focus));
        let mut out: Vec<Rect> = if anchor_c.index() != focus_c.index() {
            Selection::new(anchor_c, focus_c)
                .geometry(&run.layout)
                .into_iter()
                .map(|(bounds, line_idx)| {
                    let mut r = rect_of(bounds);
                    if let Some(line) = run.layout.get(line_idx) {
                        let metrics = line.metrics();
                        let range = line.text_range();
                        // A line's advance takes in the space it was broken
                        // at, which comes after its last glyph.
                        let line_end = metrics.offset + metrics.advance;
                        let glyphs_end = line_end - metrics.trailing_whitespace;
                        if !with_line_end_space {
                            r.width = r.width.min((glyphs_end - r.x).max(0.0));
                        } else if metrics.trailing_whitespace > 0.0
                            && sel_end >= range.end
                            && line_end > r.x + r.width
                        {
                            r.width = line_end - r.x;
                        }
                    }
                    r
                })
                .collect()
        } else {
            Vec::new()
        };
        if !with_line_end_space {
            out.retain(|r| r.width > 0.0);
            return out;
        }

        // Parley collapses selection geometry to empty/0-width on whitespace-only
        // runs. Cover the run's full advance, which takes in the trailing
        // whitespace, so selected spaces highlight visually.
        if out.iter().all(|r| r.width <= 0.0) {
            out.clear();
            for line in run.layout.lines() {
                let range = line.text_range();
                let overlap_start = sel_start.max(range.start);
                let overlap_end = sel_end.min(range.end);
                if overlap_start >= overlap_end {
                    continue;
                }
                let metrics = line.metrics();
                let full_w = metrics.advance;
                let line_len = range.end.saturating_sub(range.start);
                if full_w > 0.0 && line_len > 0 {
                    let frac_start = (overlap_start - range.start) as f32 / line_len as f32;
                    let frac_end = (overlap_end - range.start) as f32 / line_len as f32;
                    let x0 = metrics.offset + full_w * frac_start;
                    let x1 = metrics.offset + full_w * frac_end;
                    let y0 = (metrics.baseline - metrics.ascent).max(0.0);
                    out.push(Rect {
                        x: x0,
                        y: y0,
                        width: (x1 - x0).max(0.0),
                        height: metrics.line_height.max(0.0),
                    });
                }
            }
        }
        out
    }
}

/// A place a caret can be, at or next to a UTF-8 offset.
fn cursor(layout: &Layout<u32>, index: u32) -> Cursor {
    Cursor::from_byte_index(layout, index as usize, Affinity::Downstream)
}

fn rect_of(bounds: BoundingBox) -> Rect {
    Rect {
        x: bounds.x0 as f32,
        y: bounds.y0 as f32,
        width: (bounds.x1 - bounds.x0) as f32,
        height: (bounds.y1 - bounds.y0) as f32,
    }
}

fn alignment_of(align: TextAlign) -> Alignment {
    match align {
        TextAlign::Start => Alignment::Start,
        TextAlign::Center => Alignment::Center,
        TextAlign::End => Alignment::End,
        TextAlign::Justify => Alignment::Justify,
    }
}

/// Re-break `run` if it does not already reflect `available_width`.
fn break_at(run: &mut Run, available_width: Option<f32>) -> bool {
    let effective_width = if run.style().white_space == WhiteSpace::NoWrap {
        None
    } else {
        available_width
    };
    let same = match (run.broken_at, effective_width) {
        (Some(a), Some(b)) => a == b,
        (None, None) => true,
        _ => false,
    };
    if same {
        return false;
    }
    run.layout.break_all_lines(effective_width);
    run.layout
        .align(alignment_of(run.flow.align), AlignmentOptions::default());
    run.broken_at = effective_width;
    true
}

fn measured_of(layout: &Layout<u32>) -> Measured {
    Measured {
        width: layout.width(),
        height: layout.height(),
        baseline: layout.get(0).map(|line| line.metrics().baseline).unwrap_or(0.0),
    }
}

fn snap_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Build a parley layout for one run, each part in its own style and any
/// single-node inline `spans` overlaid in the same shaping pass.
fn shape(
    font_cx: &mut FontContext,
    layout_cx: &mut LayoutContext<u32>,
    content: &str,
    parts: &[Part],
    spans: &[TextSpan],
    flow: &Flow,
    scale: f32,
) -> (Layout<u32>, Vec<BrushPaint>) {
    let mut builder = layout_cx.ranged_builder(font_cx, content, scale, true);
    let mut brushes: Vec<BrushPaint> = Vec::with_capacity(parts.len() + spans.len());
    if let Some(height) = flow.line_height {
        builder.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(
            height,
        )));
    }
    for (index, part) in parts.iter().enumerate() {
        let end = parts
            .get(index + 1)
            .map_or(content.len(), |next| next.start);
        let range = part.start..end;
        let style = &part.style;
        brushes.push(BrushPaint {
            color: style.color,
            underline: style.decoration == TextDecoration::Underline,
            strikethrough: style.decoration == TextDecoration::LineThrough,
        });
        builder.push(StyleProperty::Brush(index as u32), range.clone());
        builder.push(
            StyleProperty::FontFamily(font_family(&style.family)),
            range.clone(),
        );
        builder.push(StyleProperty::FontSize(style.size), range.clone());
        builder.push(
            StyleProperty::FontWeight(FontWeight::new(style.weight as f32)),
            range.clone(),
        );
        if style.letter_spacing != 0.0 {
            builder.push(StyleProperty::LetterSpacing(style.letter_spacing), range.clone());
        }
        if style.italic {
            builder.push(StyleProperty::FontStyle(FontStyle::Italic), range);
        }
    }
    for span in spans {
        let start = snap_char_boundary(content, span.start as usize);
        let end = snap_char_boundary(content, span.end as usize);
        if start >= end {
            continue;
        }
        let range = start..end;
        if span.color.is_some() || span.underline.is_some() || span.strikethrough.is_some() {
            let base = parts
                .iter()
                .rev()
                .find(|p| p.start <= start)
                .unwrap_or(&parts[0]);
            let brush_id = brushes.len() as u32;
            brushes.push(BrushPaint {
                color: span.color.unwrap_or(base.style.color),
                underline: span
                    .underline
                    .unwrap_or(base.style.decoration == TextDecoration::Underline),
                strikethrough: span
                    .strikethrough
                    .unwrap_or(base.style.decoration == TextDecoration::LineThrough),
            });
            builder.push(StyleProperty::Brush(brush_id), range.clone());
        }
        if let Some(weight) = span.weight {
            builder.push(
                StyleProperty::FontWeight(FontWeight::new(weight as f32)),
                range.clone(),
            );
        }
        if let Some(italic) = span.italic {
            let fs = if italic {
                FontStyle::Italic
            } else {
                FontStyle::Normal
            };
            builder.push(StyleProperty::FontStyle(fs), range.clone());
        }
        if let Some(ref family) = span.font_family {
            builder.push(StyleProperty::FontFamily(font_family(family)), range);
        }
    }
    (builder.build(content), brushes)
}

fn push_unique_family<'a>(out: &mut Vec<FontFamilyName<'a>>, candidate: FontFamilyName<'a>) {
    if !out.contains(&candidate) {
        out.push(candidate);
    }
}

/// Resolve a CSS font-family string or comma-separated list, appending generic
/// and symbol fallback families so technical and shortcut symbols (such as
/// `⌘⇧⌥⌃⌫↵⎋↑↓`) fall back cleanly across fonts instead of rendering `.notdef`.
fn font_family(family: &str) -> FontFamily<'_> {
    let mut families = Vec::new();
    for entry in FontFamilyName::parse_css_list(family).flatten() {
        push_unique_family(&mut families, entry);
    }
    if families.is_empty() && !family.trim().is_empty() {
        push_unique_family(
            &mut families,
            FontFamilyName::Named(Cow::Borrowed(family.trim())),
        );
    }
    let fallbacks = [
        FontFamilyName::Generic(GenericFamily::UiSansSerif),
        FontFamilyName::Generic(GenericFamily::SystemUi),
        FontFamilyName::Generic(GenericFamily::SansSerif),
        FontFamilyName::Generic(GenericFamily::Monospace),
        FontFamilyName::Named(Cow::Borrowed("Apple Symbols")),
        FontFamilyName::Named(Cow::Borrowed("Zapf Dingbats")),
        FontFamilyName::Named(Cow::Borrowed("Hiragino Sans")),
        FontFamilyName::Named(Cow::Borrowed("Menlo")),
        FontFamilyName::Named(Cow::Borrowed("Symbols Nerd Font Mono")),
        FontFamilyName::Named(Cow::Borrowed("DejaVu Sans")),
        FontFamilyName::Named(Cow::Borrowed("DejaVu Sans Mono")),
        FontFamilyName::Named(Cow::Borrowed("Noto Sans Symbols")),
        FontFamilyName::Named(Cow::Borrowed("Noto Sans Symbols 2")),
        FontFamilyName::Named(Cow::Borrowed("Segoe UI Symbol")),
    ];
    for fallback in fallbacks {
        push_unique_family(&mut families, fallback);
    }
    FontFamily::List(Cow::Owned(families))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_registered_run_measures_wider_than_tall() {
        let mut text = TextEngine::new();
        let id = text.register_run("Hello, world", &TextStyle::default());
        let m = text.measure_run(id, None);
        assert!(m.width > 0.0, "width was {}", m.width);
        assert!(m.height > 0.0, "height was {}", m.height);
        assert!(
            m.width > m.height,
            "one unwrapped line should be wider than tall, got {m:?}"
        );
        assert!(m.baseline > 0.0 && m.baseline <= m.height, "baseline {m:?}");
    }

    /// The reason measurement lives inside the solve: the same string is one
    /// line at its natural width and several at a fraction of it.
    #[test]
    fn a_narrow_width_wraps_and_grows_taller() {
        let mut text = TextEngine::new();
        let id = text.register_run(
            "The quick brown fox jumps over the lazy dog",
            &TextStyle::default(),
        );
        let wide = text.measure_run(id, None);
        let narrow = text.measure_run(id, Some(wide.width / 4.0));
        assert!(narrow.height > wide.height, "wide {wide:?} narrow {narrow:?}");
        assert!(narrow.width <= wide.width, "wide {wide:?} narrow {narrow:?}");
    }

    #[test]
    fn measuring_back_at_the_old_width_restores_the_old_size() {
        let mut text = TextEngine::new();
        let id = text.register_run("The quick brown fox jumps over", &TextStyle::default());
        let wide = text.measure_run(id, None);
        text.measure_run(id, Some(wide.width / 3.0));
        assert_eq!(text.measure_run(id, None), wide);
    }

    /// The two intrinsic widths a shrink-to-fit box chooses between: the
    /// longest word, and the whole string unwrapped.
    #[test]
    fn min_content_is_narrower_than_max_content() {
        let mut text = TextEngine::new();
        let id = text.register_run(
            "The quick brown fox jumps over the lazy dog",
            &TextStyle::default(),
        );
        let (min, max) = text.content_widths(id).expect("a registered run");
        assert!(min > 0.0 && min < max, "min {min} max {max}");

        // max-content is the unconstrained measurement.
        let unconstrained = text.measure_run(id, None);
        assert!(
            (unconstrained.width - max).abs() < 1.0,
            "unconstrained {unconstrained:?} vs max {max}"
        );

        // At min-content the text wraps as hard as it can, so it is tallest.
        let narrow = text.measure_run(id, Some(min));
        assert!(narrow.height > unconstrained.height, "{narrow:?}");
    }

    #[test]
    fn a_released_id_is_reused() {
        let mut text = TextEngine::new();
        let a = text.register_run("a", &TextStyle::default());
        text.release_run(a);
        assert!(text.get(a).is_none());
        assert_eq!(text.register_run("b", &TextStyle::default()), a);
        assert_eq!(text.get(a).map(Run::content), Some("b"));
    }

    #[test]
    fn update_keeps_the_id_and_changes_the_size() {
        let mut text = TextEngine::new();
        let id = text.register_run("x", &TextStyle::default());
        let short = text.measure_run(id, None);
        text.update_run(id, "xxxxxxxxxxxxxxxx", &TextStyle::default());
        let long = text.measure_run(id, None);
        assert!(long.width > short.width, "short {short:?} long {long:?}");
    }

    #[test]
    fn a_bigger_size_measures_bigger() {
        let mut text = TextEngine::new();
        let small = TextStyle {
            size: 12.0,
            ..TextStyle::default()
        };
        let large = TextStyle {
            size: 48.0,
            ..TextStyle::default()
        };
        let a = text.register_run("Hello", &small);
        let b = text.register_run("Hello", &large);
        let (a, b) = (text.measure_run(a, None), text.measure_run(b, None));
        assert!(b.width > a.width && b.height > a.height, "{a:?} vs {b:?}");
    }

    /// One line of text, measured, which is how a run is when a frame draws
    /// it.
    fn a_line(text: &mut TextEngine, content: &str) -> (u32, Measured) {
        let id = text.register_run(content, &TextStyle::default());
        let measured = text.measure_run(id, None);
        (id, measured)
    }

    /// A caret moves right as its index grows, stands as tall as the line,
    /// and sits at the two ends of the run for the first and last index.
    #[test]
    fn a_caret_is_where_its_index_is() {
        let mut text = TextEngine::new();
        let (id, line) = a_line(&mut text, "caret");
        let at = |index| text.caret(id, index, 2.0).expect("a run");

        let lefts: Vec<f32> = (0..=5).map(|index| at(index).x).collect();
        assert!(lefts.windows(2).all(|pair| pair[0] < pair[1]), "{lefts:?}");
        assert!(lefts[0].abs() <= 2.0, "{lefts:?}");
        assert!(
            (lefts[5] - line.width).abs() <= 2.0,
            "{lefts:?} in {line:?}"
        );
        assert_eq!(at(2).width, 2.0);
        // The caret covers the line and a pixel or so above and below it.
        assert!((at(2).height - line.height).abs() <= 3.0, "{:?}", at(2));
    }

    /// A point gives the index nearest it: the left half of a letter the
    /// index before the letter, the right half the one after. A point outside
    /// the run gives its nearer end.
    #[test]
    fn a_point_is_nearest_one_index() {
        let mut text = TextEngine::new();
        let (id, line) = a_line(&mut text, "point");
        let middle = line.height / 2.0;
        let edge = |index| text.caret(id, index, 0.0).expect("a run").x;
        let (second, third) = (edge(1), edge(2));
        let quarter = (third - second) / 4.0;

        assert_eq!(text.index_at(id, second + quarter, middle), 1);
        assert_eq!(text.index_at(id, third - quarter, middle), 2);
        assert_eq!(text.index_at(id, -50.0, middle), 0);
        assert_eq!(text.index_at(id, line.width + 50.0, middle), 5);
        assert_eq!(text.index_at(id, line.width + 50.0, -50.0), 5, "above");
    }

    /// Indexes count UTF-8 bytes, and never fall inside a character: `é` is
    /// two bytes and one place to step over.
    #[test]
    fn an_index_counts_bytes_and_keeps_out_of_characters() {
        let mut text = TextEngine::new();
        let (id, line) = a_line(&mut text, "né");
        let at = |index| text.caret(id, index, 0.0).expect("a run").x;

        assert!((at(3) - line.width).abs() <= 1.0, "after the é");
        assert!(
            at(2) == at(1) || at(2) == at(3),
            "an index inside the é is moved to one of its edges"
        );
        assert_eq!(text.index_at(id, line.width + 50.0, 5.0), 3);
    }

    /// A selection covers the text between its two places whichever way
    /// round they are, and nothing when they are the same.
    #[test]
    fn a_selection_covers_what_is_between_its_ends() {
        let mut text = TextEngine::new();
        let (id, _) = a_line(&mut text, "select");
        let edge = |index| text.caret(id, index, 0.0).expect("a run").x;

        let forwards = text.selection(id, 1, 4);
        assert_eq!(forwards.len(), 1, "one line");
        assert!((forwards[0].x - edge(1)).abs() < 0.5, "{forwards:?}");
        assert!((forwards[0].x + forwards[0].width - edge(4)).abs() < 0.5);
        assert_eq!(text.selection(id, 4, 1), forwards, "made backwards");
        assert!(text.selection(id, 3, 3).is_empty());
    }

    /// "one two" broken after "one " has the space at the end of its first
    /// line. A selection of both words covers that space, so that it shows
    /// as selected. The glyph boxes of the same range stop at the "e".
    #[test]
    fn glyph_boxes_leave_out_the_space_a_line_was_broken_at() {
        let mut text = TextEngine::new();
        let (_, one) = a_line(&mut text, "one");
        let id = text.register_run("one two", &TextStyle::default());
        // Room for either word and not for both.
        text.measure_run(id, Some(one.width * 1.5));

        let (_, one_and_space) = a_line(&mut text, "one two");
        let space = one_and_space.width - one.width - a_line(&mut text, "two").1.width;

        let selected = text.selection(id, 0, 7);
        let boxes = text.glyph_boxes(id, 0, 7);
        assert_eq!((selected.len(), boxes.len()), (2, 2), "two lines");
        assert!((boxes[0].width - one.width).abs() < 0.5, "{boxes:?}");
        assert!(
            (selected[0].width - (one.width + space)).abs() < 0.5,
            "the word and one space: {selected:?}"
        );
        assert_eq!(selected[1], boxes[1], "the last line ends with a glyph");
    }

    /// A run with no content is still a line: it has a height for the box
    /// round it, and a caret at its start. An empty text field depends on
    /// both.
    #[test]
    fn an_empty_run_is_one_line_with_a_caret() {
        let mut text = TextEngine::new();
        let (empty, measured) = a_line(&mut text, "");
        let (_, full) = a_line(&mut text, "x");

        assert_eq!(measured.width, 0.0);
        assert!((measured.height - full.height).abs() < 1.0, "{measured:?}");
        let caret = text.caret(empty, 0, 2.0).expect("a run");
        assert!((caret.height - full.height).abs() <= 3.0, "{caret:?}");
        assert_eq!(text.index_at(empty, 40.0, 5.0), 0);
    }

    /// Several texts shaped as one are one run. Its content is the texts
    /// joined, a part in a larger size makes it wider than the same words in
    /// one size, and its lines break across the parts.
    #[test]
    fn parts_are_shaped_and_broken_as_one() {
        let mut text = TextEngine::new();
        let plain = TextStyle::default();
        let large = TextStyle {
            size: plain.size * 1.5,
            ..TextStyle::default()
        };
        let parts = [
            ("The quick ", &plain),
            ("brown fox jumps", &large),
            (" over the lazy dog", &plain),
        ];
        let flow = Flow::default();

        let id = text.register_parts(&parts, &flow);
        let same_words = text.register_run("The quick brown fox jumps over the lazy dog", &plain);

        let run = text.get(id).expect("a run");
        assert_eq!(run.content(), "The quick brown fox jumps over the lazy dog");
        let (one, other) = (
            text.measure_run(id, None),
            text.measure_run(same_words, None),
        );
        assert!(one.width > other.width, "{one:?} against {other:?}");
        let narrow = text.measure_run(id, Some(one.width / 3.0));
        assert!(narrow.height > one.height * 2.0, "{narrow:?}");
    }

    /// A centred flow starts a short line in from the edge of the width it
    /// was broken at, and one that starts at the start does not.
    #[test]
    fn a_centred_run_starts_its_line_in_from_the_edge() {
        let mut text = TextEngine::new();
        let style = TextStyle::default();
        let centred = Flow {
            align: TextAlign::Center,
            ..Flow::default()
        };
        let at_start = text.register_parts(&[("short", &style)], &Flow::default());
        let in_middle = text.register_parts(&[("short", &style)], &centred);
        let width = text.measure_run(at_start, None).width;
        text.measure_run(at_start, Some(400.0));
        text.measure_run(in_middle, Some(400.0));

        let start = |id| text.caret(id, 0, 0.0).expect("a run").x;
        assert_eq!(start(at_start), 0.0);
        assert!((start(in_middle) - (400.0 - width) / 2.0).abs() < 1.0);
    }

    /// A line height is a multiple of the text size, so twice the size's
    /// worth makes a line about that tall.
    #[test]
    fn a_line_height_sets_how_far_apart_lines_are() {
        let mut text = TextEngine::new();
        let style = TextStyle {
            size: 20.0,
            ..TextStyle::default()
        };
        let tall = Flow {
            line_height: Some(2.0),
            ..Flow::default()
        };
        let id = text.register_parts(&[("one line", &style)], &tall);

        let measured = text.measure_run(id, None);
        assert!((measured.height - 40.0).abs() < 1.0, "{measured:?}");
    }

    #[test]
    fn register_monospace_font_gives_uniform_character_advance() {
        let font_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../zenafx-web/fonts/DejaVuSansMono.ttf");
        let bytes = std::fs::read(&font_path).expect("bundled DejaVuSansMono.ttf");
        let mut text = TextEngine::new();
        assert!(text.register_monospace_font(bytes) > 0);
        for family in ["monospace", "ui-monospace"] {
            let mono = TextStyle {
                family: family.to_owned(),
                size: 14.0,
                ..TextStyle::default()
            };
            let narrow = text.register_run("iiii", &mono);
            let wide = text.register_run("WWWW", &mono);
            let w_i = text.measure_run(narrow, None).width;
            let w_w = text.measure_run(wide, None).width;
            assert!(w_i > 0.0, "{family} measured zero width");
            assert!(
                (w_i - w_w).abs() < 0.1,
                "expected equal {family} widths for iiii ({w_i}) and WWWW ({w_w})"
            );
        }
    }

    #[test]
    fn letter_spacing_nowrap_and_ellipsis() {
        let mut text = TextEngine::new();
        let plain = TextStyle::default();
        let spaced = TextStyle {
            letter_spacing: 4.0,
            ..TextStyle::default()
        };
        let a = text.register_run("Hello World", &plain);
        let b = text.register_run("Hello World", &spaced);
        let wa = text.measure_run(a, None).width;
        let wb = text.measure_run(b, None).width;
        assert!(wb > wa + 20.0, "letter spacing should widen text: {wa} vs {wb}");

        let nowrap = TextStyle {
            white_space: WhiteSpace::NoWrap,
            text_overflow: TextOverflow::Ellipsis,
            ..TextStyle::default()
        };
        let nw = text.register_run("The quick brown fox jumps over the lazy dog", &nowrap);
        let single_h = text.measure_run(nw, None).height;
        let narrow = text.measure_run(nw, Some(60.0));
        assert!((narrow.height - single_h).abs() < 0.5, "NoWrap should stay single line");
        text.prepare_ellipsis(nw, 60.0);
        let run = text.get(nw).unwrap();
        assert!(run.is_ellipsized(), "should ellipsize when constrained to 60px");
        assert!(run.paint_layout().width() <= 61.0, "ellipsized width should fit: {}", run.paint_layout().width());

        // Regression test: `NoWrap` + `Ellipsis` measured unconstrained and placed
        // via Taffy's layout solver must never self-truncate to `...`.
        let label = text.register_run("Port Window", &nowrap);
        let m = text.measure_run(label, None);
        text.prepare_ellipsis(label, m.width);
        assert!(
            !text.get(label).unwrap().is_ellipsized(),
            "unconstrained NoWrap+Ellipsis run must fit its own measured width ({})",
            m.width
        );
    }

    #[test]
    fn inline_spans_move_line_and_word_bounds() {
        let mut text = TextEngine::new();
        let red = Color::rgb(0.9, 0.1, 0.1);
        let blue = Color::rgb(0.1, 0.3, 0.9);
        let base = TextStyle {
            color: Color::rgb(0.1, 0.1, 0.1),
            ..TextStyle::default()
        };
        let spans = vec![
            TextSpan {
                start: 0,
                end: 3,
                color: Some(red),
                weight: Some(700),
                italic: None,
                font_family: None,
                underline: Some(true),
                strikethrough: None,
            },
            TextSpan {
                start: 4,
                end: 9,
                color: Some(blue),
                weight: None,
                italic: Some(true),
                font_family: None,
                underline: None,
                strikethrough: Some(true),
            },
        ];
        let id = text.register_run_with_spans("let alpha = 42\nnext line here", &base, &spans);
        let _ = text.measure_run(id, None);
        let run = text.get(id).unwrap();
        assert_eq!(run.color_of(1), red);
        assert_eq!(run.decorations_of(1), (true, false));
        assert_eq!(run.color_of(2), blue);
        assert_eq!(run.decorations_of(2), (false, true));

        // Vertical line navigation preserves preferred x and moves down/up.
        let x_col = text.caret(id, 4, 0.0).unwrap().x;
        let down = text.move_line(id, 4, 1, Some(x_col));
        assert!(down >= 15, "expected offset on second line, got {down}");
        let back_up = text.move_line(id, down, -1, Some(x_col));
        assert!((back_up as isize - 4).abs() <= 1, "expected back near 4, got {back_up}");

        let (ws, we) = text.word_bounds(id, 5);
        assert_eq!((ws, we), (4, 9));
    }

    #[test]
    fn flow_parts_preserve_weight_italic_and_strikethrough() {
        let mut text = TextEngine::new();
        let plain = TextStyle::default();
        let bold = TextStyle {
            weight: 700,
            ..TextStyle::default()
        };
        let italic = TextStyle {
            italic: true,
            ..TextStyle::default()
        };
        let strike = TextStyle {
            decoration: TextDecoration::LineThrough,
            ..TextStyle::default()
        };
        let id = text.register_parts(
            &[
                ("Plain ", &plain),
                ("Strong ", &bold),
                ("Emphasis ", &italic),
                ("Deprecated", &strike),
            ],
            &Flow::default(),
        );
        let measured = text.measure_run(id, None);
        assert!(measured.width > 0.0 && measured.height > 0.0);
        let run = text.get(id).expect("flow run registered");
        assert_eq!(run.decorations_of(0), (false, false));
        assert_eq!(run.decorations_of(1), (false, false));
        assert_eq!(run.decorations_of(2), (false, false));
        assert_eq!(run.decorations_of(3), (false, true));
    }

    #[test]
    fn text_metrics_reports_real_parley_font_metrics() {
        let mut text = TextEngine::new();
        let style = TextStyle {
            size: 24.0,
            ..TextStyle::default()
        };
        let id = text.register_run("Hxp Baseline", &style);
        let measured = text.measure_run(id, None);
        let m = text.text_metrics(id).expect("text_metrics for shaped run");
        assert!((m.width - measured.width).abs() < 0.01);
        assert!((m.height - measured.height).abs() < 0.01);
        assert!(m.baseline > 0.0, "expected positive baseline: {m:?}");
        assert!(m.ascent > 0.0, "expected positive ascent: {m:?}");
        assert!(m.descent > 0.0, "expected positive descent: {m:?}");
        assert!(m.cap_height > 0.0 && m.cap_height <= m.ascent + 2.0);
        assert!(m.x_height > 0.0 && m.x_height < m.cap_height);
        assert!(m.line_height >= m.ascent + m.descent - 0.5);

        // Empty run also returns positive fallback metrics cleanly.
        let empty_id = text.register_run("", &style);
        let _ = text.measure_run(empty_id, None);
        let empty_m = text.text_metrics(empty_id).expect("metrics for empty run");
        assert!(empty_m.baseline > 0.0 && empty_m.cap_height > 0.0 && empty_m.x_height > 0.0);
    }

    #[test]
    fn kbd_mac_symbols_glyph_check() {
        let mut text = TextEngine::new();
        let font_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../zenafx-web/fonts/DejaVuSansMono.ttf");
        let bytes = std::fs::read(&font_path).expect("bundled DejaVuSansMono.ttf");
        text.register_monospace_font(bytes);
        for fam in [
            "monospace",
            "ui-sans-serif, system-ui, sans-serif",
            "system-ui",
            "sans-serif",
            "'Unknown Display Font', ui-sans-serif, system-ui, sans-serif",
        ] {
            let style = TextStyle {
                family: fam.to_owned(),
                size: 14.0,
                ..TextStyle::default()
            };
            let id = text.register_run("⌘⇧⌥⌃⌫↵⎋↑↓", &style);
            let _ = text.measure_run(id, None);
            let run = text.get(id).unwrap();
            let mut missing = 0;
            let mut total = 0;
            for line in run.paint_layout().lines() {
                for item in line.items() {
                    if let parley::PositionedLayoutItem::GlyphRun(gr) = item {
                        for g in gr.positioned_glyphs() {
                            total += 1;
                            if g.id == 0 {
                                missing += 1;
                            }
                        }
                    }
                }
            }
            assert_eq!(total, 9, "expected all 9 shortcut glyphs for {fam:?}");
            assert_eq!(missing, 0, "expected zero missing glyphs for {fam:?}");
        }
    }
}
