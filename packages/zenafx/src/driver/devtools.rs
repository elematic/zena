//! Console DevTools formatting and live Inspect Mode / Perf Monitoring helpers.

use std::fmt::Write as _;

use zenafx_render::core::{DrawStats, RenderCore, RenderNodeInspect};
use zenafx_render::scene::NodeStyle;
use zenafx_render::types::{Color, Edges, Overflow, Size};

/// Per-frame timing breakdown and render counters.
#[derive(Copy, Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct FramePerf {
    pub frame_index: u64,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub total_nodes: u32,
    pub visible_nodes: u32,
    pub quads: u32,
    pub glyph_runs: u32,
    pub solves: u32,
    pub did_solve: bool,
    pub solve_us: u64,
    pub display_list_us: u64,
    pub raster_us: u64,
    pub present_us: u64,
    pub guest_entries: u32,
    pub writes: u32,
    pub events_delivered: u32,
}

impl FramePerf {
    pub fn from_parts(
        frame_index: u64,
        width: u32,
        height: u32,
        scale: f32,
        solves: u32,
        stats: DrawStats,
        raster_us: u64,
        present_us: u64,
        guest_entries: u32,
        writes: u32,
        events_delivered: u32,
    ) -> Self {
        Self {
            frame_index,
            width,
            height,
            scale,
            total_nodes: stats.total_nodes,
            visible_nodes: stats.visible_nodes,
            quads: stats.quads,
            glyph_runs: stats.glyph_runs,
            solves,
            did_solve: stats.did_solve,
            solve_us: stats.solve_us,
            display_list_us: stats.display_list_us,
            raster_us,
            present_us,
            guest_entries,
            writes,
            events_delivered,
        }
    }

    pub fn total_us(&self) -> u64 {
        self.solve_us + self.display_list_us + self.raster_us + self.present_us
    }
}

/// Format a compact single-line performance summary for `--perf` console output.
pub fn format_perf_line(p: &FramePerf) -> String {
    let total_ms = (p.total_us() as f64) / 1000.0;
    let solve_ms = (p.solve_us as f64) / 1000.0;
    let list_ms = (p.display_list_us as f64) / 1000.0;
    let raster_ms = (p.raster_us as f64) / 1000.0;
    let present_ms = (p.present_us as f64) / 1000.0;
    let solved = if p.did_solve { "solve" } else { "cached" };
    format!(
        "[zfx perf] frame #{} ({}x{} @{:.2}x): {:.2}ms [{} {:.2}ms, list {:.2}ms, raster {:.2}ms, present {:.2}ms] nodes={}/{} quads={} glyphs={} solves={} writes={} entries={}",
        p.frame_index,
        p.width,
        p.height,
        p.scale,
        total_ms,
        solved,
        solve_ms,
        list_ms,
        raster_ms,
        present_ms,
        p.visible_nodes,
        p.total_nodes,
        p.quads,
        p.glyph_runs,
        p.solves,
        p.writes,
        p.guest_entries,
    )
}

/// Format a human-readable DevTools report for one inspected render node,
/// including its ancestor chain, box model, scroll metrics, interaction flags,
/// and resolved style values.
pub fn format_node_inspection(core: &RenderCore, id: u32) -> Option<String> {
    let info = core.inspect_node(id)?;
    let mut chain = Vec::new();
    let mut cur = Some(id);
    while let Some(nid) = cur {
        if let Some(n) = core.inspect_node(nid) {
            chain.push(format!("{}#{}", n.kind, n.id));
            cur = n.parent;
        } else {
            break;
        }
    }
    chain.reverse();

    let mut out = String::new();
    let _ = writeln!(out, "=== ZenaFX Inspector: {}#{} ===", info.kind, info.id);
    let _ = writeln!(out, "  path: {}", chain.join(" > "));
    if let Some(b) = info.bounds {
        let content_w = (b.width - info.padding.left - info.padding.right).max(0.0);
        let content_h = (b.height - info.padding.top - info.padding.bottom).max(0.0);
        let _ = writeln!(
            out,
            "  bounds: x={:.1} y={:.1} w={:.1} h={:.1} (content {:.1}x{:.1})",
            b.x, b.y, b.width, b.height, content_w, content_h
        );
    } else {
        let _ = writeln!(out, "  bounds: <unplaced>");
    }
    let _ = writeln!(out, "  padding: {}", format_edges(info.padding));
    if info.overflow_x != Overflow::Clip
        || info.overflow_y != Overflow::Clip
        || info.scroll != (0.0, 0.0)
        || info.reach.is_some_and(|r| r.width > 0.0 || r.height > 0.0)
    {
        let reach = info.reach.unwrap_or(Size {
            width: 0.0,
            height: 0.0,
        });
        let _ = writeln!(
            out,
            "  scroll: ({:.1}, {:.1}) reach=({:.1}, {:.1}) overflow=({:?}, {:?})",
            info.scroll.0, info.scroll.1, reach.width, reach.height, info.overflow_x, info.overflow_y
        );
    }

    match &info.style {
        NodeStyle::Nothing => {
            let _ = writeln!(out, "  style: nothing");
        }
        NodeStyle::Fill(bs) => {
            let _ = writeln!(
                out,
                "  style: fill bg={} border={} ({:.1}px) radius={:.1} opacity={:.2}",
                opt_color(bs.background),
                opt_color(bs.border_color),
                bs.border_width,
                bs.corner_radius,
                bs.opacity
            );
        }
        NodeStyle::Text(tc) => {
            let _ = writeln!(
                out,
                "  style: text family=\"{}\" size={:.1} weight={} italic={} color={}",
                tc.style.family,
                tc.style.size,
                tc.style.weight,
                tc.style.italic,
                format_color(tc.style.color)
            );
        }
        NodeStyle::Vector(vg) => {
            let _ = writeln!(
                out,
                "  style: vector viewBox={}x{} layers={} color={} opacity={:.2}",
                vg.view_box.width,
                vg.view_box.height,
                vg.layers.len(),
                format_color(vg.color),
                vg.opacity
            );
        }
        NodeStyle::Image(ic) => {
            let _ = writeln!(
                out,
                "  style: image id={} fit={:?} opacity={:.2} radius={:.1}",
                ic.image, ic.fit, ic.opacity, ic.corner_radius
            );
        }
    }

    if let Some(ref text) = info.text {
        let preview = if text.len() > 80 {
            format!("{}...", &text[..80])
        } else {
            text.clone()
        };
        let _ = writeln!(out, "  text: {:?}", preview);
    }

    let mut flags = Vec::new();
    if info.focusable {
        flags.push("focusable");
    }
    if info.editable {
        flags.push("editable");
    }
    if info.unselectable {
        flags.push("unselectable");
    }
    if info.hovered {
        flags.push("hovered");
    }
    if info.pressed {
        flags.push("pressed");
    }
    if info.focused {
        flags.push("focused");
    }
    if info.spilled {
        flags.push("spilled");
    }
    let _ = writeln!(
        out,
        "  flags: [{}] cursor={:?} children={}",
        flags.join(", "),
        info.cursor,
        info.children.len()
    );
    Some(out)
}

/// Deterministic, human-readable text snapshot of the entire render tree for
/// scene snapshot testing in Zena.
pub fn format_scene_snapshot(nodes: &[RenderNodeInspect]) -> String {
    let mut by_id = std::collections::HashMap::new();
    for n in nodes {
        by_id.insert(n.id, n);
    }
    let Some(root) = nodes.first() else {
        return "<empty scene>\n".to_owned();
    };
    let mut out = String::new();
    write_snapshot_subtree(&by_id, root.id, 0, &mut out);
    out
}

fn write_snapshot_subtree(
    by_id: &std::collections::HashMap<u32, &RenderNodeInspect>,
    id: u32,
    depth: usize,
    out: &mut String,
) {
    let Some(n) = by_id.get(&id) else {
        return;
    };
    for _ in 0..depth {
        out.push_str("  ");
    }
    let _ = write!(out, "{}", n.kind);
    if let Some(b) = n.bounds {
        let _ = write!(
            out,
            " [{:.0},{:.0} {:.0}x{:.0}]",
            b.x, b.y, b.width, b.height
        );
    }
    if let Some(ref t) = n.text {
        let _ = write!(out, " {:?}", t);
    }
    if let NodeStyle::Fill(bs) = &n.style {
        if let Some(bg) = bs.background {
            let _ = write!(out, " bg={}", format_color(bg));
        }
        if let Some(bc) = bs.border_color
            && bs.border_width > 0.0
        {
            let _ = write!(out, " border={:.0}px/{}", bs.border_width, format_color(bc));
        }
        if bs.corner_radius > 0.0 {
            let _ = write!(out, " r={:.0}", bs.corner_radius);
        }
    } else if let NodeStyle::Vector(vg) = &n.style {
        let _ = write!(
            out,
            " vb={}x{} layers={} color={} op={:.2}",
            vg.view_box.width,
            vg.view_box.height,
            vg.layers.len(),
            format_color(vg.color),
            vg.opacity
        );
    } else if let NodeStyle::Image(ic) = &n.style {
        let _ = write!(
            out,
            " id={} r={:.0} op={:.2}",
            ic.image, ic.corner_radius, ic.opacity
        );
    }
    if n.focused {
        out.push_str(" :focused");
    }
    if n.hovered {
        out.push_str(" :hovered");
    }
    if n.pressed {
        out.push_str(" :pressed");
    }
    out.push('\n');
    for &child in &n.children {
        write_snapshot_subtree(by_id, child, depth + 1, out);
    }
}

fn format_edges(e: Edges) -> String {
    if e.top == e.right && e.right == e.bottom && e.bottom == e.left {
        format!("{:.1}px", e.top)
    } else if e.top == e.bottom && e.left == e.right {
        format!("y={:.1}px x={:.1}px", e.top, e.left)
    } else {
        format!(
            "t={:.1} r={:.1} b={:.1} l={:.1}",
            e.top, e.right, e.bottom, e.left
        )
    }
}

fn opt_color(c: Option<Color>) -> String {
    match c {
        Some(c) => format_color(c),
        None => "none".to_owned(),
    }
}

pub fn format_color(c: Color) -> String {
    let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    let a = (c.a.clamp(0.0, 1.0) * 255.0).round() as u8;
    if a == 255 {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
    }
}
