//! Compact little-endian binary codec for crossing the JS <-> wasm32 `RenderCore` boundary.

use zenafx_render::core::{
    BoxOp, ChildrenOp, ContentOp, CoreEvent, CreateOp, CursorOp, InteractionOp, LayoutOp,
    NodeScroll, NodeSize, OverlayOp, RenderNodeDef, RenderOp, SemanticsOp, StatesOp, StyleOp,
    TextCaretsOp, TextDecorationsOp, TextSpansOp, TextStyleOp, WatchFlags, WatchedOp,
};
use zenafx_render::events::{KeyEvent, Modifiers};
use zenafx_render::scene::{Cursor, NodeStyle, TextContent};
use zenafx_render::types::{
    A11yStates, Align, Axis, BorderColors, BoxStyle, CaretStyle, Color, Corners, CubicCurve,
    DecorationLayer, DecorationUnderline, Edges, FillRule, Flex, FlexWrap, Flow,
    ImageContent, ImageFit, Inset, Justify, Layout, Length, LineCap, LineJoin, LiveRegion,
    Outline, Overflow, OverlayAnchor, OverlayDismissReason, OverlaySpec, OverlayTier, OwnBox,
    PathCmd, PathData, Placement, Point, Position, QuadCurve, RangeDecoration, Rect,
    RenderNodeMetrics, Role, Semantics, Shadow, TextAlign, TextCaret, TextDecoration,
    TextMetrics, TextOverflow, TextSpan, TextStyle, VectorGraphic, VectorLayer, VectorPaint,
    VectorStroke, WhiteSpace,
};

pub struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    pub fn u8(&mut self) -> Option<u8> {
        let b = *self.data.get(self.pos)?;
        self.pos += 1;
        Some(b)
    }

    pub fn bool(&mut self) -> Option<bool> {
        Some(self.u8()? != 0)
    }

    pub fn u16(&mut self) -> Option<u16> {
        let slice = self.data.get(self.pos..self.pos + 2)?;
        self.pos += 2;
        Some(u16::from_le_bytes([slice[0], slice[1]]))
    }

    pub fn u32(&mut self) -> Option<u32> {
        let slice = self.data.get(self.pos..self.pos + 4)?;
        self.pos += 4;
        Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
    }

    pub fn f32(&mut self) -> Option<f32> {
        Some(f32::from_bits(self.u32()?))
    }

    pub fn string(&mut self) -> Option<String> {
        let len = self.u32()? as usize;
        let bytes = self.data.get(self.pos..self.pos + len)?;
        self.pos += len;
        Some(String::from_utf8_lossy(bytes).into_owned())
    }

    pub fn opt_string(&mut self) -> Option<Option<String>> {
        match self.u8()? {
            0 => Some(None),
            _ => Some(Some(self.string()?)),
        }
    }

    pub fn opt_u8(&mut self) -> Option<Option<u8>> {
        match self.u8()? {
            0 => Some(None),
            _ => Some(Some(self.u8()?)),
        }
    }

    pub fn opt_u16(&mut self) -> Option<Option<u16>> {
        match self.u8()? {
            0 => Some(None),
            _ => Some(Some(self.u16()?)),
        }
    }

    pub fn opt_bool(&mut self) -> Option<Option<bool>> {
        match self.u8()? {
            0 => Some(None),
            _ => Some(Some(self.bool()?)),
        }
    }

    pub fn point(&mut self) -> Option<Point> {
        Some(Point {
            x: self.f32()?,
            y: self.f32()?,
        })
    }

    pub fn rect(&mut self) -> Option<Rect> {
        Some(Rect {
            x: self.f32()?,
            y: self.f32()?,
            width: self.f32()?,
            height: self.f32()?,
        })
    }

    pub fn opt_f32(&mut self) -> Option<Option<f32>> {
        match self.u8()? {
            0 => Some(None),
            _ => Some(Some(self.f32()?)),
        }
    }

    pub fn color(&mut self) -> Option<Color> {
        Some(Color {
            r: self.f32()?,
            g: self.f32()?,
            b: self.f32()?,
            a: self.f32()?,
        })
    }

    pub fn opt_color(&mut self) -> Option<Option<Color>> {
        match self.u8()? {
            0 => Some(None),
            _ => Some(Some(self.color()?)),
        }
    }

    pub fn edges(&mut self) -> Option<Edges> {
        Some(Edges {
            top: self.f32()?,
            right: self.f32()?,
            bottom: self.f32()?,
            left: self.f32()?,
        })
    }

    pub fn opt_edges(&mut self) -> Option<Option<Edges>> {
        match self.u8()? {
            0 => Some(None),
            _ => Some(Some(self.edges()?)),
        }
    }

    pub fn corners(&mut self) -> Option<Corners> {
        Some(Corners {
            top_left: self.f32()?,
            top_right: self.f32()?,
            bottom_right: self.f32()?,
            bottom_left: self.f32()?,
        })
    }

    pub fn opt_corners(&mut self) -> Option<Option<Corners>> {
        match self.u8()? {
            0 => Some(None),
            _ => Some(Some(self.corners()?)),
        }
    }

    pub fn border_colors(&mut self) -> Option<BorderColors> {
        Some(BorderColors {
            top: self.opt_color()?,
            right: self.opt_color()?,
            bottom: self.opt_color()?,
            left: self.opt_color()?,
        })
    }

    pub fn opt_border_colors(&mut self) -> Option<Option<BorderColors>> {
        match self.u8()? {
            0 => Some(None),
            _ => Some(Some(self.border_colors()?)),
        }
    }

    pub fn shadow(&mut self) -> Option<Shadow> {
        Some(Shadow {
            offset_x: self.f32()?,
            offset_y: self.f32()?,
            blur: self.f32()?,
            spread: self.f32()?,
            color: self.color()?,
        })
    }

    pub fn opt_shadow(&mut self) -> Option<Option<Shadow>> {
        match self.u8()? {
            0 => Some(None),
            _ => Some(Some(self.shadow()?)),
        }
    }

    pub fn outline(&mut self) -> Option<Outline> {
        Some(Outline {
            width: self.f32()?,
            color: self.color()?,
            offset: self.f32()?,
        })
    }

    pub fn opt_outline(&mut self) -> Option<Option<Outline>> {
        match self.u8()? {
            0 => Some(None),
            _ => Some(Some(self.outline()?)),
        }
    }

    pub fn box_style(&mut self) -> Option<BoxStyle> {
        Some(BoxStyle {
            background: self.opt_color()?,
            border_color: self.opt_color()?,
            border_colors: self.opt_border_colors()?,
            border_width: self.f32()?,
            border_widths: self.opt_edges()?,
            corner_radius: self.f32()?,
            corner_radii: self.opt_corners()?,
            opacity: self.f32()?,
            shadow: self.opt_shadow()?,
            outline: self.opt_outline()?,
        })
    }

    pub fn text_style(&mut self) -> Option<TextStyle> {
        let family = self.string()?;
        let size = self.f32()?;
        let weight = self.u16()?;
        let italic = self.bool()?;
        let color = self.color()?;
        let decoration = match self.u8()? {
            0 => TextDecoration::None,
            1 => TextDecoration::Underline,
            2 => TextDecoration::LineThrough,
            _ => return None,
        };
        let letter_spacing = self.f32()?;
        let white_space = match self.u8()? {
            0 => WhiteSpace::Normal,
            1 => WhiteSpace::NoWrap,
            _ => return None,
        };
        let text_overflow = match self.u8()? {
            0 => TextOverflow::Clip,
            1 => TextOverflow::Ellipsis,
            _ => return None,
        };
        Some(TextStyle {
            family,
            size,
            weight,
            italic,
            color,
            decoration,
            letter_spacing,
            white_space,
            text_overflow,
        })
    }

    pub fn length(&mut self) -> Option<Length> {
        match self.u8()? {
            0 => Some(Length::Auto),
            1 => Some(Length::Px(self.f32()?)),
            2 => Some(Length::Percent(self.f32()?)),
            _ => None,
        }
    }

    pub fn inset(&mut self) -> Option<Inset> {
        Some(Inset {
            top: self.length()?,
            right: self.length()?,
            bottom: self.length()?,
            left: self.length()?,
        })
    }

    pub fn align(&mut self) -> Option<Align> {
        match self.u8()? {
            0 => Some(Align::Start),
            1 => Some(Align::Center),
            2 => Some(Align::End),
            3 => Some(Align::Stretch),
            _ => None,
        }
    }

    pub fn opt_align(&mut self) -> Option<Option<Align>> {
        match self.u8()? {
            0 => Some(None),
            _ => Some(Some(self.align()?)),
        }
    }

    pub fn overflow(&mut self) -> Option<Overflow> {
        match self.u8()? {
            0 => Some(Overflow::Clip),
            1 => Some(Overflow::Hidden),
            2 => Some(Overflow::Scroll),
            _ => None,
        }
    }

    pub fn flex(&mut self) -> Option<Flex> {
        let axis = match self.u8()? {
            0 => Axis::Row,
            1 => Axis::Column,
            _ => return None,
        };
        let justify_content = match self.u8()? {
            0 => Justify::Start,
            1 => Justify::Center,
            2 => Justify::End,
            3 => Justify::SpaceBetween,
            4 => Justify::SpaceAround,
            5 => Justify::SpaceEvenly,
            _ => return None,
        };
        let align_items = self.align()?;
        let wrap = match self.u8()? {
            0 => FlexWrap::NoWrap,
            1 => FlexWrap::Wrap,
            2 => FlexWrap::WrapReverse,
            _ => return None,
        };
        Some(Flex {
            axis,
            justify_content,
            align_items,
            wrap,
            gap: self.f32()?,
        })
    }

    pub fn own_box(&mut self) -> Option<OwnBox> {
        let width = self.length()?;
        let height = self.length()?;
        let min_width = self.length()?;
        let max_width = self.length()?;
        let min_height = self.length()?;
        let max_height = self.length()?;
        let aspect_ratio = self.opt_f32()?;
        let grow = self.f32()?;
        let shrink = self.f32()?;
        let align_self = self.opt_align()?;
        let padding = self.edges()?;
        let margin = self.edges()?;
        let position = match self.u8()? {
            0 => Position::Relative,
            1 => Position::Absolute,
            _ => return None,
        };
        let inset = self.inset()?;
        let overflow_x = self.overflow()?;
        let overflow_y = self.overflow()?;
        let scale = self.f32()?;
        Some(OwnBox {
            width,
            height,
            min_width,
            max_width,
            min_height,
            max_height,
            aspect_ratio,
            grow,
            shrink,
            align_self,
            padding,
            margin,
            position,
            inset,
            overflow_x,
            overflow_y,
            scale,
        })
    }

    pub fn flow(&mut self) -> Option<Flow> {
        let align = match self.u8()? {
            0 => TextAlign::Start,
            1 => TextAlign::Center,
            2 => TextAlign::End,
            3 => TextAlign::Justify,
            _ => return None,
        };
        let line_height = self.opt_f32()?;
        Some(Flow { align, line_height })
    }

    pub fn layout(&mut self) -> Option<Layout> {
        match self.u8()? {
            0 => Some(Layout::Flex(self.flex()?)),
            1 => Some(Layout::Flow(self.flow()?)),
            _ => None,
        }
    }

    pub fn path_cmd(&mut self) -> Option<PathCmd> {
        match self.u8()? {
            0 => Some(PathCmd::MoveTo(self.point()?)),
            1 => Some(PathCmd::LineTo(self.point()?)),
            2 => Some(PathCmd::QuadTo(QuadCurve {
                cx: self.f32()?,
                cy: self.f32()?,
                x: self.f32()?,
                y: self.f32()?,
            })),
            3 => Some(PathCmd::CubicTo(CubicCurve {
                c1x: self.f32()?,
                c1y: self.f32()?,
                c2x: self.f32()?,
                c2y: self.f32()?,
                x: self.f32()?,
                y: self.f32()?,
            })),
            4 => Some(PathCmd::Close),
            _ => None,
        }
    }

    pub fn path_data(&mut self) -> Option<PathData> {
        match self.u8()? {
            0 => {
                let n = self.u32()? as usize;
                let mut cmds = Vec::with_capacity(n);
                for _ in 0..n {
                    cmds.push(self.path_cmd()?);
                }
                Some(PathData::Commands(cmds))
            }
            1 => Some(PathData::Svg(self.string()?)),
            _ => None,
        }
    }

    pub fn vector_paint(&mut self) -> Option<VectorPaint> {
        match self.u8()? {
            0 => Some(VectorPaint::CurrentColor(self.f32()?)),
            1 => Some(VectorPaint::Solid(self.color()?)),
            _ => None,
        }
    }

    pub fn opt_vector_paint(&mut self) -> Option<Option<VectorPaint>> {
        match self.u8()? {
            0 => Some(None),
            _ => Some(Some(self.vector_paint()?)),
        }
    }

    pub fn vector_stroke(&mut self) -> Option<VectorStroke> {
        let paint = self.vector_paint()?;
        let width = self.f32()?;
        let line_cap = match self.u8()? {
            0 => LineCap::Butt,
            1 => LineCap::Round,
            2 => LineCap::Square,
            _ => return None,
        };
        let line_join = match self.u8()? {
            0 => LineJoin::Miter,
            1 => LineJoin::Round,
            2 => LineJoin::Bevel,
            _ => return None,
        };
        Some(VectorStroke {
            paint,
            width,
            line_cap,
            line_join,
        })
    }

    pub fn opt_vector_stroke(&mut self) -> Option<Option<VectorStroke>> {
        match self.u8()? {
            0 => Some(None),
            _ => Some(Some(self.vector_stroke()?)),
        }
    }

    pub fn vector_layer(&mut self) -> Option<VectorLayer> {
        let path = self.path_data()?;
        let fill = self.opt_vector_paint()?;
        let stroke = self.opt_vector_stroke()?;
        let fill_rule = match self.u8()? {
            0 => FillRule::NonZero,
            1 => FillRule::EvenOdd,
            _ => return None,
        };
        Some(VectorLayer {
            path,
            fill,
            stroke,
            fill_rule,
        })
    }

    pub fn vector_graphic(&mut self) -> Option<VectorGraphic> {
        let view_box = self.rect()?;
        let n = self.u32()? as usize;
        let mut layers = Vec::with_capacity(n);
        for _ in 0..n {
            layers.push(self.vector_layer()?);
        }
        let color = self.color()?;
        let opacity = self.f32()?;
        Some(VectorGraphic {
            view_box,
            layers,
            color,
            opacity,
        })
    }

    pub fn image_content(&mut self) -> Option<ImageContent> {
        let image = self.u32()?;
        let fit = match self.u8()? {
            0 => ImageFit::Contain,
            1 => ImageFit::Cover,
            2 => ImageFit::Fill,
            3 => ImageFit::None,
            _ => return None,
        };
        let opacity = self.f32()?;
        let corner_radius = self.f32()?;
        let corner_radii = self.opt_corners()?;
        Some(ImageContent {
            image,
            fit,
            opacity,
            corner_radius,
            corner_radii,
        })
    }

    pub fn node_style(&mut self) -> Option<NodeStyle> {
        match self.u8()? {
            0 => Some(NodeStyle::Nothing),
            1 => Some(NodeStyle::Fill(self.box_style()?)),
            2 => Some(NodeStyle::Text(TextContent {
                content: self.string()?,
                style: self.text_style()?,
            })),
            3 => Some(NodeStyle::Vector(self.vector_graphic()?)),
            4 => Some(NodeStyle::Image(self.image_content()?)),
            _ => None,
        }
    }

    pub fn overlay_tier(&mut self) -> Option<OverlayTier> {
        match self.u8()? {
            0 => Some(OverlayTier::Drawer),
            1 => Some(OverlayTier::Dialog),
            2 => Some(OverlayTier::Popover),
            3 => Some(OverlayTier::Menu),
            4 => Some(OverlayTier::Toast),
            5 => Some(OverlayTier::Tooltip),
            _ => None,
        }
    }

    pub fn placement(&mut self) -> Option<Placement> {
        match self.u8()? {
            0 => Some(Placement::TopStart),
            1 => Some(Placement::TopCenter),
            2 => Some(Placement::TopEnd),
            3 => Some(Placement::BottomStart),
            4 => Some(Placement::BottomCenter),
            5 => Some(Placement::BottomEnd),
            6 => Some(Placement::LeftStart),
            7 => Some(Placement::LeftCenter),
            8 => Some(Placement::LeftEnd),
            9 => Some(Placement::RightStart),
            10 => Some(Placement::RightCenter),
            11 => Some(Placement::RightEnd),
            _ => None,
        }
    }

    pub fn opt_overlay_anchor(&mut self) -> Option<Option<OverlayAnchor>> {
        match self.u8()? {
            0 => Some(None),
            _ => Some(Some(OverlayAnchor {
                target: self.u32()?,
                placement: self.placement()?,
                main_offset: self.f32()?,
                cross_offset: self.f32()?,
                flip: self.bool()?,
                shift: self.bool()?,
            })),
        }
    }

    pub fn opt_overlay_spec(&mut self) -> Option<Option<OverlaySpec>> {
        match self.u8()? {
            0 => Some(None),
            _ => Some(Some(OverlaySpec {
                tier: self.overlay_tier()?,
                anchor: self.opt_overlay_anchor()?,
                modal: self.bool()?,
                scrim_color: self.opt_color()?,
                dismiss_on_outside: self.bool()?,
                dismiss_on_escape: self.bool()?,
            })),
        }
    }

    pub fn text_span(&mut self) -> Option<TextSpan> {
        Some(TextSpan {
            start: self.u32()?,
            end: self.u32()?,
            color: self.opt_color()?,
            weight: self.opt_u16()?,
            italic: self.opt_bool()?,
            font_family: self.opt_string()?,
            underline: self.opt_bool()?,
            strikethrough: self.opt_bool()?,
        })
    }

    pub fn range_decoration(&mut self) -> Option<RangeDecoration> {
        let start = self.u32()?;
        let end = self.u32()?;
        let background = self.opt_color()?;
        let border_color = self.opt_color()?;
        let border_width = self.f32()?;
        let corner_radius = self.f32()?;
        let underline_style = match self.u8()? {
            0 => DecorationUnderline::None,
            1 => DecorationUnderline::Solid,
            2 => DecorationUnderline::Dashed,
            3 => DecorationUnderline::Wavy,
            _ => return None,
        };
        let underline_color = self.opt_color()?;
        let layer = match self.u8()? {
            0 => DecorationLayer::BehindText,
            1 => DecorationLayer::OverText,
            _ => return None,
        };
        Some(RangeDecoration {
            start,
            end,
            background,
            border_color,
            border_width,
            corner_radius,
            underline_style,
            underline_color,
            layer,
        })
    }

    pub fn text_caret(&mut self) -> Option<TextCaret> {
        let offset = self.u32()?;
        let style = match self.u8()? {
            0 => CaretStyle::Bar,
            1 => CaretStyle::Block,
            2 => CaretStyle::Underline,
            _ => return None,
        };
        let color = self.color()?;
        Some(TextCaret {
            offset,
            style,
            color,
        })
    }

    pub fn cursor(&mut self) -> Option<Cursor> {
        Cursor::from_index(self.u8()? as usize)
    }

    pub fn watch_flags(&mut self) -> Option<WatchFlags> {
        let bits = self.u8()?;
        let mut flags = WatchFlags::empty();
        if (bits & (1 << 0)) != 0 {
            flags |= WatchFlags::HOVERED;
        }
        if (bits & (1 << 1)) != 0 {
            flags |= WatchFlags::PRESSED;
        }
        if (bits & (1 << 2)) != 0 {
            flags |= WatchFlags::FOCUSED;
        }
        if (bits & (1 << 3)) != 0 {
            flags |= WatchFlags::SIZE;
        }
        if (bits & (1 << 4)) != 0 {
            flags |= WatchFlags::SCROLL;
        }
        if (bits & (1 << 5)) != 0 {
            flags |= WatchFlags::FOCUS_VISIBLE;
        }
        Some(flags)
    }

    pub fn semantics(&mut self) -> Option<Semantics> {
        let role = Role::from_u8(self.u8()?)?;
        let name = self.opt_string()?;
        let description = self.opt_string()?;
        let level = self.opt_u8()?;
        let live = LiveRegion::from_u8(self.u8()?)?;
        let value_now = self.opt_f32()?;
        let value_min = self.opt_f32()?;
        let value_max = self.opt_f32()?;
        let value_text = self.opt_string()?;
        Some(Semantics {
            role,
            name,
            description,
            level,
            live,
            value_now,
            value_min,
            value_max,
            value_text,
        })
    }

    pub fn opt_semantics(&mut self) -> Option<Option<Semantics>> {
        match self.u8()? {
            0 => Some(None),
            _ => Some(Some(self.semantics()?)),
        }
    }

    pub fn a11y_states(&mut self) -> Option<A11yStates> {
        Some(A11yStates::from_bits_truncate(self.u16()?))
    }

    pub fn render_node_def(&mut self) -> Option<RenderNodeDef> {
        Some(RenderNodeDef {
            own_box: self.own_box()?,
            layout: self.layout()?,
            style: self.node_style()?,
            cursor: self.cursor()?,
            focusable: self.bool()?,
            editable: self.bool()?,
            unselectable: self.bool()?,
            watched: self.watch_flags()?,
            semantics: self.opt_semantics()?,
            states: self.a11y_states()?,
        })
    }

    pub fn opt_u32(&mut self) -> Option<Option<u32>> {
        match self.u8()? {
            0 => Some(None),
            _ => Some(Some(self.u32()?)),
        }
    }

    pub fn render_op(&mut self) -> Option<RenderOp> {
        match self.u8()? {
            0 => Some(RenderOp::Create(CreateOp {
                id: self.u32()?,
                def: self.render_node_def()?,
            })),
            1 => Some(RenderOp::Remove(self.u32()?)),
            2 => Some(RenderOp::SetRoot(self.opt_u32()?)),
            3 => {
                let parent = self.u32()?;
                let n = self.u32()? as usize;
                let mut children = Vec::with_capacity(n);
                for _ in 0..n {
                    children.push(self.u32()?);
                }
                Some(RenderOp::SetChildren(ChildrenOp { parent, children }))
            }
            4 => Some(RenderOp::SetBox(BoxOp {
                id: self.u32()?,
                own_box: self.own_box()?,
            })),
            5 => Some(RenderOp::SetLayout(LayoutOp {
                id: self.u32()?,
                layout: self.layout()?,
            })),
            6 => Some(RenderOp::SetStyle(StyleOp {
                id: self.u32()?,
                style: self.node_style()?,
            })),
            7 => Some(RenderOp::SetContent(ContentOp {
                id: self.u32()?,
                content: self.string()?,
            })),
            8 => Some(RenderOp::SetTextStyle(TextStyleOp {
                id: self.u32()?,
                style: self.text_style()?,
            })),
            9 => Some(RenderOp::SetCursor(CursorOp {
                id: self.u32()?,
                cursor: self.cursor()?,
            })),
            10 => Some(RenderOp::SetInteraction(InteractionOp {
                id: self.u32()?,
                focusable: self.bool()?,
                editable: self.bool()?,
                unselectable: self.bool()?,
            })),
            11 => Some(RenderOp::SetWatched(WatchedOp {
                id: self.u32()?,
                watched: self.watch_flags()?,
            })),
            12 => Some(RenderOp::SetSemantics(SemanticsOp {
                id: self.u32()?,
                semantics: self.opt_semantics()?,
            })),
            13 => Some(RenderOp::SetStates(StatesOp {
                id: self.u32()?,
                states: self.a11y_states()?,
            })),
            14 => Some(RenderOp::SetOverlay(OverlayOp {
                id: self.u32()?,
                overlay: self.opt_overlay_spec()?,
            })),
            15 => {
                let id = self.u32()?;
                let n = self.u32()? as usize;
                let mut spans = Vec::with_capacity(n);
                for _ in 0..n {
                    spans.push(self.text_span()?);
                }
                Some(RenderOp::SetTextSpans(TextSpansOp { id, spans }))
            }
            16 => {
                let id = self.u32()?;
                let n = self.u32()? as usize;
                let mut decorations = Vec::with_capacity(n);
                for _ in 0..n {
                    decorations.push(self.range_decoration()?);
                }
                Some(RenderOp::SetTextDecorations(TextDecorationsOp {
                    id,
                    decorations,
                }))
            }
            17 => {
                let id = self.u32()?;
                let n = self.u32()? as usize;
                let mut carets = Vec::with_capacity(n);
                for _ in 0..n {
                    carets.push(self.text_caret()?);
                }
                Some(RenderOp::SetTextCarets(TextCaretsOp { id, carets }))
            }
            _ => None,
        }
    }

    pub fn render_ops(&mut self) -> Option<Vec<RenderOp>> {
        let n = self.u32()? as usize;
        let mut ops = Vec::with_capacity(n);
        for _ in 0..n {
            ops.push(self.render_op()?);
        }
        Some(ops)
    }

    pub fn key_event(&mut self) -> Option<KeyEvent> {
        let down = self.bool()?;
        let key = self.string()?;
        let code = self.string()?;
        let mods = self.u8()?;
        let repeat = self.bool()?;
        let text = match self.u8()? {
            0 => None,
            _ => Some(self.string()?),
        };
        Some(KeyEvent {
            down,
            key,
            code,
            modifiers: Modifiers {
                shift: (mods & 1) != 0,
                control: (mods & 2) != 0,
                alt: (mods & 4) != 0,
                meta: (mods & 8) != 0,
            },
            repeat,
            text,
        })
    }
}

pub fn push_opt_u32(val: Option<u32>, out: &mut Vec<u8>) {
    match val {
        None => out.push(0),
        Some(v) => {
            out.push(1);
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
}

pub fn pack_modifiers(m: Modifiers) -> u8 {
    u8::from(m.shift)
        | (u8::from(m.control) << 1)
        | (u8::from(m.alt) << 2)
        | (u8::from(m.meta) << 3)
}

pub fn push_core_events(events: &[CoreEvent], out: &mut Vec<u8>) {
    out.extend_from_slice(&(events.len() as u32).to_le_bytes());
    for ev in events {
        match ev {
            CoreEvent::HoverTarget(id) => {
                out.push(0);
                push_opt_u32(*id, out);
            }
            CoreEvent::PressTarget(id) => {
                out.push(1);
                push_opt_u32(*id, out);
            }
            CoreEvent::FocusTarget(id) => {
                out.push(2);
                push_opt_u32(*id, out);
            }
            CoreEvent::SizesChanged(list) => {
                out.push(3);
                out.extend_from_slice(&(list.len() as u32).to_le_bytes());
                for NodeSize { id, width, height } in list {
                    out.extend_from_slice(&id.to_le_bytes());
                    out.extend_from_slice(&width.to_le_bytes());
                    out.extend_from_slice(&height.to_le_bytes());
                }
            }
            CoreEvent::ScrollChanged(list) => {
                out.push(4);
                out.extend_from_slice(&(list.len() as u32).to_le_bytes());
                for NodeScroll {
                    id,
                    scroll_x,
                    scroll_y,
                    reach_x,
                    reach_y,
                } in list
                {
                    out.extend_from_slice(&id.to_le_bytes());
                    out.extend_from_slice(&scroll_x.to_le_bytes());
                    out.extend_from_slice(&scroll_y.to_le_bytes());
                    out.extend_from_slice(&reach_x.to_le_bytes());
                    out.extend_from_slice(&reach_y.to_le_bytes());
                }
            }
            CoreEvent::EnvChanged(env) => {
                out.push(5);
                out.push(u8::from(env.prefers_dark));
                out.push(u8::from(env.prefers_reduced_motion));
                out.push(u8::from(env.prefers_high_contrast));
                out.push(u8::from(env.is_mac));
                out.extend_from_slice(&env.text_scale.to_le_bytes());
            }
            CoreEvent::OverlayDismissed(ev) => {
                out.push(6);
                out.extend_from_slice(&ev.id.to_le_bytes());
                let r = match ev.reason {
                    OverlayDismissReason::OutsideClick => 0,
                    OverlayDismissReason::Escape => 1,
                };
                out.push(r);
            }
            CoreEvent::FocusVisible(vis) => {
                out.push(7);
                out.push(u8::from(*vis));
            }
        }
    }
}

pub fn encode_core_events(events: &[CoreEvent], out: &mut Vec<u8>) {
    out.clear();
    push_core_events(events, out);
}

pub fn encode_pointer_outcome(
    was_captured: bool,
    needs_redraw: bool,
    target: Option<u32>,
    click_count: u8,
    modifiers: Modifiers,
    events: &[CoreEvent],
    out: &mut Vec<u8>,
) {
    out.clear();
    out.push(u8::from(was_captured));
    out.push(u8::from(needs_redraw));
    push_opt_u32(target, out);
    out.push(click_count);
    out.push(pack_modifiers(modifiers));
    push_core_events(events, out);
}

pub fn encode_draw_outcome(
    events: &[CoreEvent],
    draw_hover: Option<Option<u32>>,
    pointer_pos: (f32, f32),
    out: &mut Vec<u8>,
) {
    out.clear();
    push_core_events(events, out);
    match draw_hover {
        None => out.push(0),
        Some(target) => {
            out.push(1);
            push_opt_u32(target, out);
        }
    }
    out.extend_from_slice(&pointer_pos.0.to_le_bytes());
    out.extend_from_slice(&pointer_pos.1.to_le_bytes());
}

pub fn encode_u32_slice(items: &[u32], out: &mut Vec<u8>) {
    out.clear();
    out.extend_from_slice(&(items.len() as u32).to_le_bytes());
    for item in items {
        out.extend_from_slice(&item.to_le_bytes());
    }
}

pub fn encode_f32_slice(items: &[f32], out: &mut Vec<u8>) {
    out.clear();
    for item in items {
        out.extend_from_slice(&item.to_le_bytes());
    }
}

pub fn encode_rects(rects: &[Rect], out: &mut Vec<u8>) {
    out.clear();
    out.extend_from_slice(&(rects.len() as u32).to_le_bytes());
    for r in rects {
        out.extend_from_slice(&r.x.to_le_bytes());
        out.extend_from_slice(&r.y.to_le_bytes());
        out.extend_from_slice(&r.width.to_le_bytes());
        out.extend_from_slice(&r.height.to_le_bytes());
    }
}

pub fn encode_node_metrics(m: &RenderNodeMetrics, out: &mut Vec<u8>) {
    out.clear();
    for v in [
        m.design_bounds.x,
        m.design_bounds.y,
        m.design_bounds.width,
        m.design_bounds.height,
        m.visual_bounds.x,
        m.visual_bounds.y,
        m.visual_bounds.width,
        m.visual_bounds.height,
        m.margin.top,
        m.margin.right,
        m.margin.bottom,
        m.margin.left,
        m.padding.top,
        m.padding.right,
        m.padding.bottom,
        m.padding.left,
        m.border_widths.top,
        m.border_widths.right,
        m.border_widths.bottom,
        m.border_widths.left,
        m.corner_radii.top_left,
        m.corner_radii.top_right,
        m.corner_radii.bottom_right,
        m.corner_radii.bottom_left,
    ] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.push(match m.axis {
        Axis::Row => 0,
        Axis::Column => 1,
    });
    out.extend_from_slice(&m.gap.to_le_bytes());
    out.extend_from_slice(&m.scale.to_le_bytes());
}

pub fn encode_text_metrics(tm: &TextMetrics, out: &mut Vec<u8>) {
    encode_f32_slice(
        &[
            tm.width,
            tm.height,
            tm.baseline,
            tm.ascent,
            tm.descent,
            tm.cap_height,
            tm.x_height,
            tm.line_height,
            tm.first_line_x,
            tm.first_line_y,
        ],
        out,
    );
}
