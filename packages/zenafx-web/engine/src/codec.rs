//! Compact little-endian binary codec for crossing the JS <-> wasm32 `RenderCore` boundary.

use zenafx_render::core::{
    BoxOp, ChildrenOp, ContentOp, CoreEvent, CreateOp, CursorOp, InteractionOp, LayoutOp,
    NodeScroll, NodeSize, RenderNodeDef, RenderOp, StyleOp, TextStyleOp, WatchFlags, WatchedOp,
};
use zenafx_render::events::{KeyEvent, Modifiers};
use zenafx_render::scene::{Cursor, NodeStyle, TextContent};
use zenafx_render::types::{
    Align, Axis, BoxStyle, Color, Edges, Flex, Flow, Justify, Layout, Length, Overflow, OwnBox,
    TextAlign, TextStyle,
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

    pub fn box_style(&mut self) -> Option<BoxStyle> {
        Some(BoxStyle {
            background: self.opt_color()?,
            border_color: self.opt_color()?,
            border_width: self.f32()?,
            corner_radius: self.f32()?,
            opacity: self.f32()?,
        })
    }

    pub fn text_style(&mut self) -> Option<TextStyle> {
        Some(TextStyle {
            family: self.string()?,
            size: self.f32()?,
            weight: self.u16()?,
            italic: self.bool()?,
            color: self.color()?,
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

    pub fn edges(&mut self) -> Option<Edges> {
        Some(Edges {
            top: self.f32()?,
            right: self.f32()?,
            bottom: self.f32()?,
            left: self.f32()?,
        })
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
            _ => return None,
        };
        let align_items = match self.u8()? {
            0 => Align::Start,
            1 => Align::Center,
            2 => Align::End,
            3 => Align::Stretch,
            _ => return None,
        };
        Some(Flex {
            axis,
            justify_content,
            align_items,
            gap: self.f32()?,
        })
    }

    pub fn own_box(&mut self) -> Option<OwnBox> {
        Some(OwnBox {
            width: self.length()?,
            height: self.length()?,
            grow: self.f32()?,
            shrink: self.f32()?,
            padding: self.edges()?,
            overflow_x: self.overflow()?,
            overflow_y: self.overflow()?,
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
        let line_height = match self.u8()? {
            0 => None,
            _ => Some(self.f32()?),
        };
        Some(Flow { align, line_height })
    }

    pub fn layout(&mut self) -> Option<Layout> {
        match self.u8()? {
            0 => Some(Layout::Flex(self.flex()?)),
            1 => Some(Layout::Flow(self.flow()?)),
            _ => None,
        }
    }

    pub fn node_style(&mut self) -> Option<NodeStyle> {
        match self.u8()? {
            0 => Some(NodeStyle::Nothing),
            1 => Some(NodeStyle::Fill(self.box_style()?)),
            2 => Some(NodeStyle::Text(TextContent {
                content: self.string()?,
                style: self.text_style()?,
            })),
            _ => None,
        }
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
        Some(flags)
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
    events: &[CoreEvent],
    out: &mut Vec<u8>,
) {
    out.clear();
    out.push(u8::from(was_captured));
    out.push(u8::from(needs_redraw));
    push_opt_u32(target, out);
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
