//! Rust mirrors of the records `zenafx:host` and `zenafx:ui/style` declare.
//!
//! These are hand-written rather than generated, because the loader binds
//! imports itself (see "Runtime linking" in `docs/design/zenafx-ui.md`) and so never gets
//! a `bindgen!` world to lift them out of. Each type here corresponds one for
//! one to a record in `packages/zenafx/wit/zenafx.wit`; the canonical-ABI
//! conversion happens where the host functions are registered.
//!
//! The `ComponentType` derive names a field or case after its Rust
//! identifier verbatim, so every name WIT spells with a hyphen carries an
//! explicit `#[component(name = ...)]`. A mismatch is caught when the
//! linker typechecks the import against the component, not at runtime.

#[cfg(feature = "wasmtime")]
use wasmtime::component::{ComponentType, Lift, Lower};

use std::sync::Arc;
use vello_cpu::Pixmap;
use vello_cpu::kurbo::BezPath;

/// Non-premultiplied sRGB, each channel 0..1.
#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Copy, Clone, Debug, PartialEq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct Edges {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Edges {
    pub const fn all(v: f32) -> Self {
        Self {
            top: v,
            right: v,
            bottom: v,
            left: v,
        }
    }

    pub fn is_zero(&self) -> bool {
        self.top <= 0.0 && self.right <= 0.0 && self.bottom <= 0.0 && self.left <= 0.0
    }
}

/// Per-corner border radii.
#[derive(Copy, Clone, Debug, PartialEq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct Corners {
    #[cfg_attr(feature = "wasmtime", component(name = "top-left"))]
    pub top_left: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "top-right"))]
    pub top_right: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "bottom-right"))]
    pub bottom_right: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "bottom-left"))]
    pub bottom_left: f32,
}

impl Corners {
    pub const fn all(v: f32) -> Self {
        Self {
            top_left: v,
            top_right: v,
            bottom_right: v,
            bottom_left: v,
        }
    }

    pub fn is_zero(&self) -> bool {
        self.top_left <= 0.0
            && self.top_right <= 0.0
            && self.bottom_right <= 0.0
            && self.bottom_left <= 0.0
    }

    pub fn inset_by(&self, widths: Edges) -> Self {
        Self {
            top_left: (self.top_left - widths.top.max(widths.left)).max(0.0),
            top_right: (self.top_right - widths.top.max(widths.right)).max(0.0),
            bottom_right: (self.bottom_right - widths.bottom.max(widths.right)).max(0.0),
            bottom_left: (self.bottom_left - widths.bottom.max(widths.left)).max(0.0),
        }
    }

    pub fn expand_by(&self, by: f32) -> Self {
        Self {
            top_left: if self.top_left > 0.0 {
                (self.top_left + by).max(0.0)
            } else {
                0.0
            },
            top_right: if self.top_right > 0.0 {
                (self.top_right + by).max(0.0)
            } else {
                0.0
            },
            bottom_right: if self.bottom_right > 0.0 {
                (self.bottom_right + by).max(0.0)
            } else {
                0.0
            },
            bottom_left: if self.bottom_left > 0.0 {
                (self.bottom_left + by).max(0.0)
            } else {
                0.0
            },
        }
    }
}

/// Optional per-side border colors (falling back to `BoxStyle::border_color`).
#[derive(Copy, Clone, Debug, PartialEq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct BorderColors {
    pub top: Option<Color>,
    pub right: Option<Color>,
    pub bottom: Option<Color>,
    pub left: Option<Color>,
}

/// Subtle outer drop shadow.
#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct Shadow {
    #[cfg_attr(feature = "wasmtime", component(name = "offset-x"))]
    pub offset_x: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "offset-y"))]
    pub offset_y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Color,
}

/// External focus ring / outline painted outside the box bounds.
#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct Outline {
    pub width: f32,
    pub color: Color,
    pub offset: f32,
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct BoxStyle {
    pub background: Option<Color>,
    #[cfg_attr(feature = "wasmtime", component(name = "border-color"))]
    pub border_color: Option<Color>,
    #[cfg_attr(feature = "wasmtime", component(name = "border-colors"))]
    pub border_colors: Option<BorderColors>,
    #[cfg_attr(feature = "wasmtime", component(name = "border-width"))]
    pub border_width: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "border-widths"))]
    pub border_widths: Option<Edges>,
    #[cfg_attr(feature = "wasmtime", component(name = "corner-radius"))]
    pub corner_radius: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "corner-radii"))]
    pub corner_radii: Option<Corners>,
    pub opacity: f32,
    pub shadow: Option<Shadow>,
    pub outline: Option<Outline>,
}

impl Default for BoxStyle {
    fn default() -> Self {
        Self {
            background: None,
            border_color: None,
            border_colors: None,
            border_width: 0.0,
            border_widths: None,
            corner_radius: 0.0,
            corner_radii: None,
            opacity: 1.0,
            shadow: None,
            outline: None,
        }
    }
}

impl BoxStyle {
    pub fn effective_border_widths(&self) -> Edges {
        self.border_widths.unwrap_or_else(|| Edges::all(self.border_width))
    }

    pub fn effective_border_colors(&self) -> BorderColors {
        match self.border_colors {
            Some(bc) => BorderColors {
                top: bc.top.or(self.border_color),
                right: bc.right.or(self.border_color),
                bottom: bc.bottom.or(self.border_color),
                left: bc.left.or(self.border_color),
            },
            None => BorderColors {
                top: self.border_color,
                right: self.border_color,
                bottom: self.border_color,
                left: self.border_color,
            },
        }
    }

    pub fn effective_corner_radii(&self) -> Corners {
        self.corner_radii.unwrap_or_else(|| Corners::all(self.corner_radius))
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum TextDecoration {
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "none"))]
    None,
    #[cfg_attr(feature = "wasmtime", component(name = "underline"))]
    Underline,
    #[cfg_attr(feature = "wasmtime", component(name = "line-through"))]
    LineThrough,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum WhiteSpace {
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "normal"))]
    Normal,
    #[cfg_attr(feature = "wasmtime", component(name = "no-wrap"))]
    NoWrap,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum TextOverflow {
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "clip"))]
    Clip,
    #[cfg_attr(feature = "wasmtime", component(name = "ellipsis"))]
    Ellipsis,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct TextStyle {
    pub family: String,
    pub size: f32,
    pub weight: u16,
    pub italic: bool,
    pub color: Color,
    pub decoration: TextDecoration,
    #[cfg_attr(feature = "wasmtime", component(name = "letter-spacing"))]
    pub letter_spacing: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "white-space"))]
    pub white_space: WhiteSpace,
    #[cfg_attr(feature = "wasmtime", component(name = "text-overflow"))]
    pub text_overflow: TextOverflow,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            family: "system-ui".to_owned(),
            size: 16.0,
            weight: 400,
            italic: false,
            color: Color::rgb(0.0, 0.0, 0.0),
            decoration: TextDecoration::None,
            letter_spacing: 0.0,
            white_space: WhiteSpace::Normal,
            text_overflow: TextOverflow::Clip,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(variant))]
pub enum Length {
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "auto"))]
    Auto,
    #[cfg_attr(feature = "wasmtime", component(name = "px"))]
    Px(f32),
    #[cfg_attr(feature = "wasmtime", component(name = "percent"))]
    Percent(f32),
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum Axis {
    #[cfg_attr(feature = "wasmtime", component(name = "row"))]
    Row,
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "column"))]
    Column,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum Justify {
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "start"))]
    Start,
    #[cfg_attr(feature = "wasmtime", component(name = "center"))]
    Center,
    #[cfg_attr(feature = "wasmtime", component(name = "end"))]
    End,
    #[cfg_attr(feature = "wasmtime", component(name = "space-between"))]
    SpaceBetween,
    #[cfg_attr(feature = "wasmtime", component(name = "space-around"))]
    SpaceAround,
    #[cfg_attr(feature = "wasmtime", component(name = "space-evenly"))]
    SpaceEvenly,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum Align {
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "start"))]
    Start,
    #[cfg_attr(feature = "wasmtime", component(name = "center"))]
    Center,
    #[cfg_attr(feature = "wasmtime", component(name = "end"))]
    End,
    #[cfg_attr(feature = "wasmtime", component(name = "stretch"))]
    Stretch,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum FlexWrap {
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "no-wrap"))]
    NoWrap,
    #[cfg_attr(feature = "wasmtime", component(name = "wrap"))]
    Wrap,
    #[cfg_attr(feature = "wasmtime", component(name = "wrap-reverse"))]
    WrapReverse,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum Position {
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "relative"))]
    Relative,
    #[cfg_attr(feature = "wasmtime", component(name = "absolute"))]
    Absolute,
}

#[derive(Copy, Clone, Debug, PartialEq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct Inset {
    pub top: Length,
    pub right: Length,
    pub bottom: Length,
    pub left: Length,
}

/// Where the lines of a flow container sit across its width.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum TextAlign {
    /// The side a line of the text's own direction starts at.
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "start"))]
    Start,
    #[cfg_attr(feature = "wasmtime", component(name = "center"))]
    Center,
    #[cfg_attr(feature = "wasmtime", component(name = "end"))]
    End,
    /// Every line but the last is spread to the full width.
    #[cfg_attr(feature = "wasmtime", component(name = "justify"))]
    Justify,
}

/// Children as text in lines.
#[derive(Copy, Clone, Debug, PartialEq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct Flow {
    pub align: TextAlign,
    /// The distance from one line to the next, as a multiple of the text
    /// size. `None` is what each font asks for.
    #[cfg_attr(feature = "wasmtime", component(name = "line-height"))]
    pub line_height: Option<f32>,
}

/// What becomes of content that does not fit in a box, on one axis.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum Overflow {
    /// Cut off at the box's edge. The box is never laid out smaller than
    /// its content, so this is for a box whose content is expected to fit.
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "clip"))]
    Clip,
    /// Cut off at the box's edge. The box may be laid out smaller than its
    /// content.
    #[cfg_attr(feature = "wasmtime", component(name = "hidden"))]
    Hidden,
    /// Cut off, and the box scrolls.
    #[cfg_attr(feature = "wasmtime", component(name = "scroll"))]
    Scroll,
}

/// A node's own box: its size, the room inside its edge, and what becomes of
/// content that does not fit. `box` in the interface, which is a keyword
/// here. Nothing in a style affects measurement.
#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct OwnBox {
    pub width: Length,
    pub height: Length,
    #[cfg_attr(feature = "wasmtime", component(name = "min-width"))]
    pub min_width: Length,
    #[cfg_attr(feature = "wasmtime", component(name = "max-width"))]
    pub max_width: Length,
    #[cfg_attr(feature = "wasmtime", component(name = "min-height"))]
    pub min_height: Length,
    #[cfg_attr(feature = "wasmtime", component(name = "max-height"))]
    pub max_height: Length,
    #[cfg_attr(feature = "wasmtime", component(name = "aspect-ratio"))]
    pub aspect_ratio: Option<f32>,
    pub grow: f32,
    pub shrink: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "align-self"))]
    pub align_self: Option<Align>,
    pub padding: Edges,
    pub margin: Edges,
    pub position: Position,
    pub inset: Inset,
    #[cfg_attr(feature = "wasmtime", component(name = "overflow-x"))]
    pub overflow_x: Overflow,
    #[cfg_attr(feature = "wasmtime", component(name = "overflow-y"))]
    pub overflow_y: Overflow,
    pub scale: f32,
}

impl Default for OwnBox {
    fn default() -> Self {
        Self {
            width: Length::Auto,
            height: Length::Auto,
            min_width: Length::Auto,
            max_width: Length::Auto,
            min_height: Length::Auto,
            max_height: Length::Auto,
            aspect_ratio: None,
            grow: 0.0,
            // CSS's default, and taffy's: a flex item may shrink below its
            // basis before it overflows.
            shrink: 1.0,
            align_self: None,
            padding: Edges::default(),
            margin: Edges::default(),
            position: Position::Relative,
            inset: Inset::default(),
            overflow_x: Overflow::Clip,
            overflow_y: Overflow::Clip,
            scale: 1.0,
        }
    }
}

/// Children as items in a row or a column.
#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct Flex {
    pub axis: Axis,
    #[cfg_attr(feature = "wasmtime", component(name = "justify-content"))]
    pub justify_content: Justify,
    #[cfg_attr(feature = "wasmtime", component(name = "align-items"))]
    pub align_items: Align,
    pub wrap: FlexWrap,
    pub gap: f32,
}

impl Default for Flex {
    fn default() -> Self {
        Self {
            axis: Axis::Column,
            justify_content: Justify::Start,
            align_items: Align::Start,
            wrap: FlexWrap::NoWrap,
            gap: 0.0,
        }
    }
}

/// How a node lays out its children.
#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(variant))]
pub enum Layout {
    #[cfg_attr(feature = "wasmtime", component(name = "flex"))]
    Flex(Flex),
    /// As text in lines: the node is a flow container.
    #[cfg_attr(feature = "wasmtime", component(name = "flow"))]
    Flow(Flow),
}

impl Default for Layout {
    fn default() -> Self {
        Self::Flex(Flex::default())
    }
}

impl Layout {
    /// How the node sets its children as text, if it is a flow container.
    pub fn flow(&self) -> Option<Flow> {
        match self {
            Self::Flow(flow) => Some(*flow),
            Self::Flex(_) => None,
        }
    }

    /// Whether `other` lays children out the way this does: both by flex,
    /// or both as text.
    pub fn is_kind_of(&self, other: &Layout) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

/// Semantic ARIA-aligned accessibility role for a render node.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum Role {
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "none"))]
    None,
    #[cfg_attr(feature = "wasmtime", component(name = "generic"))]
    Generic,
    #[cfg_attr(feature = "wasmtime", component(name = "group"))]
    Group,
    #[cfg_attr(feature = "wasmtime", component(name = "region"))]
    Region,
    #[cfg_attr(feature = "wasmtime", component(name = "button"))]
    Button,
    #[cfg_attr(feature = "wasmtime", component(name = "link"))]
    Link,
    #[cfg_attr(feature = "wasmtime", component(name = "checkbox"))]
    Checkbox,
    #[cfg_attr(feature = "wasmtime", component(name = "radio"))]
    Radio,
    #[cfg_attr(feature = "wasmtime", component(name = "radio-group"))]
    RadioGroup,
    #[cfg_attr(feature = "wasmtime", component(name = "switch"))]
    Switch,
    #[cfg_attr(feature = "wasmtime", component(name = "slider"))]
    Slider,
    #[cfg_attr(feature = "wasmtime", component(name = "progress-bar"))]
    ProgressBar,
    #[cfg_attr(feature = "wasmtime", component(name = "meter"))]
    Meter,
    #[cfg_attr(feature = "wasmtime", component(name = "text-input"))]
    TextInput,
    #[cfg_attr(feature = "wasmtime", component(name = "search-box"))]
    SearchBox,
    #[cfg_attr(feature = "wasmtime", component(name = "spin-button"))]
    SpinButton,
    #[cfg_attr(feature = "wasmtime", component(name = "combo-box"))]
    ComboBox,
    #[cfg_attr(feature = "wasmtime", component(name = "list-box"))]
    ListBox,
    #[cfg_attr(feature = "wasmtime", component(name = "list-option"))]
    ListOption,
    #[cfg_attr(feature = "wasmtime", component(name = "menu"))]
    Menu,
    #[cfg_attr(feature = "wasmtime", component(name = "menu-bar"))]
    MenuBar,
    #[cfg_attr(feature = "wasmtime", component(name = "menu-item"))]
    MenuItem,
    #[cfg_attr(feature = "wasmtime", component(name = "menu-item-checkbox"))]
    MenuItemCheckbox,
    #[cfg_attr(feature = "wasmtime", component(name = "menu-item-radio"))]
    MenuItemRadio,
    #[cfg_attr(feature = "wasmtime", component(name = "tab-list"))]
    TabList,
    #[cfg_attr(feature = "wasmtime", component(name = "tab"))]
    Tab,
    #[cfg_attr(feature = "wasmtime", component(name = "tab-panel"))]
    TabPanel,
    #[cfg_attr(feature = "wasmtime", component(name = "dialog"))]
    Dialog,
    #[cfg_attr(feature = "wasmtime", component(name = "alert-dialog"))]
    AlertDialog,
    #[cfg_attr(feature = "wasmtime", component(name = "alert"))]
    Alert,
    #[cfg_attr(feature = "wasmtime", component(name = "status"))]
    Status,
    #[cfg_attr(feature = "wasmtime", component(name = "tooltip"))]
    Tooltip,
    #[cfg_attr(feature = "wasmtime", component(name = "toolbar"))]
    Toolbar,
    #[cfg_attr(feature = "wasmtime", component(name = "separator"))]
    Separator,
    #[cfg_attr(feature = "wasmtime", component(name = "heading"))]
    Heading,
    #[cfg_attr(feature = "wasmtime", component(name = "label"))]
    Label,
    #[cfg_attr(feature = "wasmtime", component(name = "item-list"))]
    ItemList,
    #[cfg_attr(feature = "wasmtime", component(name = "list-item"))]
    ListItem,
    #[cfg_attr(feature = "wasmtime", component(name = "tree"))]
    Tree,
    #[cfg_attr(feature = "wasmtime", component(name = "tree-item"))]
    TreeItem,
    #[cfg_attr(feature = "wasmtime", component(name = "table"))]
    Table,
    #[cfg_attr(feature = "wasmtime", component(name = "row"))]
    Row,
    #[cfg_attr(feature = "wasmtime", component(name = "cell"))]
    Cell,
    #[cfg_attr(feature = "wasmtime", component(name = "column-header"))]
    ColumnHeader,
    #[cfg_attr(feature = "wasmtime", component(name = "grid"))]
    Grid,
    #[cfg_attr(feature = "wasmtime", component(name = "grid-cell"))]
    GridCell,
    #[cfg_attr(feature = "wasmtime", component(name = "image"))]
    Image,
    #[cfg_attr(feature = "wasmtime", component(name = "scroll-bar"))]
    ScrollBar,
    #[cfg_attr(feature = "wasmtime", component(name = "navigation"))]
    Navigation,
    #[cfg_attr(feature = "wasmtime", component(name = "main"))]
    Main,
    #[cfg_attr(feature = "wasmtime", component(name = "complementary"))]
    Complementary,
    #[cfg_attr(feature = "wasmtime", component(name = "banner"))]
    Banner,
    #[cfg_attr(feature = "wasmtime", component(name = "content-info"))]
    ContentInfo,
}

impl Role {
    pub const fn as_aria_str(self) -> &'static str {
        match self {
            Role::None => "none",
            Role::Generic => "generic",
            Role::Group => "group",
            Role::Region => "region",
            Role::Button => "button",
            Role::Link => "link",
            Role::Checkbox => "checkbox",
            Role::Radio => "radio",
            Role::RadioGroup => "radiogroup",
            Role::Switch => "switch",
            Role::Slider => "slider",
            Role::ProgressBar => "progressbar",
            Role::Meter => "meter",
            Role::TextInput => "textbox",
            Role::SearchBox => "searchbox",
            Role::SpinButton => "spinbutton",
            Role::ComboBox => "combobox",
            Role::ListBox => "listbox",
            Role::ListOption => "option",
            Role::Menu => "menu",
            Role::MenuBar => "menubar",
            Role::MenuItem => "menuitem",
            Role::MenuItemCheckbox => "menuitemcheckbox",
            Role::MenuItemRadio => "menuitemradio",
            Role::TabList => "tablist",
            Role::Tab => "tab",
            Role::TabPanel => "tabpanel",
            Role::Dialog => "dialog",
            Role::AlertDialog => "alertdialog",
            Role::Alert => "alert",
            Role::Status => "status",
            Role::Tooltip => "tooltip",
            Role::Toolbar => "toolbar",
            Role::Separator => "separator",
            Role::Heading => "heading",
            Role::Label => "label",
            Role::ItemList => "list",
            Role::ListItem => "listitem",
            Role::Tree => "tree",
            Role::TreeItem => "treeitem",
            Role::Table => "table",
            Role::Row => "row",
            Role::Cell => "cell",
            Role::ColumnHeader => "columnheader",
            Role::Grid => "grid",
            Role::GridCell => "gridcell",
            Role::Image => "img",
            Role::ScrollBar => "scrollbar",
            Role::Navigation => "navigation",
            Role::Main => "main",
            Role::Complementary => "complementary",
            Role::Banner => "banner",
            Role::ContentInfo => "contentinfo",
        }
    }

    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Role::None),
            1 => Some(Role::Generic),
            2 => Some(Role::Group),
            3 => Some(Role::Region),
            4 => Some(Role::Button),
            5 => Some(Role::Link),
            6 => Some(Role::Checkbox),
            7 => Some(Role::Radio),
            8 => Some(Role::RadioGroup),
            9 => Some(Role::Switch),
            10 => Some(Role::Slider),
            11 => Some(Role::ProgressBar),
            12 => Some(Role::Meter),
            13 => Some(Role::TextInput),
            14 => Some(Role::SearchBox),
            15 => Some(Role::SpinButton),
            16 => Some(Role::ComboBox),
            17 => Some(Role::ListBox),
            18 => Some(Role::ListOption),
            19 => Some(Role::Menu),
            20 => Some(Role::MenuBar),
            21 => Some(Role::MenuItem),
            22 => Some(Role::MenuItemCheckbox),
            23 => Some(Role::MenuItemRadio),
            24 => Some(Role::TabList),
            25 => Some(Role::Tab),
            26 => Some(Role::TabPanel),
            27 => Some(Role::Dialog),
            28 => Some(Role::AlertDialog),
            29 => Some(Role::Alert),
            30 => Some(Role::Status),
            31 => Some(Role::Tooltip),
            32 => Some(Role::Toolbar),
            33 => Some(Role::Separator),
            34 => Some(Role::Heading),
            35 => Some(Role::Label),
            36 => Some(Role::ItemList),
            37 => Some(Role::ListItem),
            38 => Some(Role::Tree),
            39 => Some(Role::TreeItem),
            40 => Some(Role::Table),
            41 => Some(Role::Row),
            42 => Some(Role::Cell),
            43 => Some(Role::ColumnHeader),
            44 => Some(Role::Grid),
            45 => Some(Role::GridCell),
            46 => Some(Role::Image),
            47 => Some(Role::ScrollBar),
            48 => Some(Role::Navigation),
            49 => Some(Role::Main),
            50 => Some(Role::Complementary),
            51 => Some(Role::Banner),
            52 => Some(Role::ContentInfo),
            _ => None,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum LiveRegion {
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "off"))]
    Off,
    #[cfg_attr(feature = "wasmtime", component(name = "polite"))]
    Polite,
    #[cfg_attr(feature = "wasmtime", component(name = "assertive"))]
    Assertive,
}

impl LiveRegion {
    pub const fn as_str(self) -> &'static str {
        match self {
            LiveRegion::Off => "off",
            LiveRegion::Polite => "polite",
            LiveRegion::Assertive => "assertive",
        }
    }

    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(LiveRegion::Off),
            1 => Some(LiveRegion::Polite),
            2 => Some(LiveRegion::Assertive),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct Semantics {
    pub role: Role,
    pub name: Option<String>,
    pub description: Option<String>,
    pub level: Option<u8>,
    pub live: LiveRegion,
    #[cfg_attr(feature = "wasmtime", component(name = "value-now"))]
    pub value_now: Option<f32>,
    #[cfg_attr(feature = "wasmtime", component(name = "value-min"))]
    pub value_min: Option<f32>,
    #[cfg_attr(feature = "wasmtime", component(name = "value-max"))]
    pub value_max: Option<f32>,
    #[cfg_attr(feature = "wasmtime", component(name = "value-text"))]
    pub value_text: Option<String>,
}

#[cfg(feature = "wasmtime")]
wasmtime::component::flags! {
    A11yStates {
        #[component(name = "checked")]
        const CHECKED;
        #[component(name = "mixed")]
        const MIXED;
        #[component(name = "selected")]
        const SELECTED;
        #[component(name = "expanded")]
        const EXPANDED;
        #[component(name = "disabled")]
        const DISABLED;
        #[component(name = "invalid")]
        const INVALID;
        #[component(name = "readonly")]
        const READONLY;
        #[component(name = "modal")]
        const MODAL;
        #[component(name = "busy")]
        const BUSY;
    }
}

#[cfg(not(feature = "wasmtime"))]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct A11yStates(u16);

#[cfg(not(feature = "wasmtime"))]
impl A11yStates {
    pub const CHECKED: Self = Self(1 << 0);
    pub const MIXED: Self = Self(1 << 1);
    pub const SELECTED: Self = Self(1 << 2);
    pub const EXPANDED: Self = Self(1 << 3);
    pub const DISABLED: Self = Self(1 << 4);
    pub const INVALID: Self = Self(1 << 5);
    pub const READONLY: Self = Self(1 << 6);
    pub const MODAL: Self = Self(1 << 7);
    pub const BUSY: Self = Self(1 << 8);

    pub const fn empty() -> Self {
        Self(0)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    pub const fn from_bits_truncate(bits: u16) -> Self {
        Self(bits & 0x1ff)
    }

    pub const fn bits(self) -> u16 {
        self.0
    }
}

#[cfg(not(feature = "wasmtime"))]
impl std::ops::BitOr for A11yStates {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

#[cfg(not(feature = "wasmtime"))]
impl std::ops::BitOrAssign for A11yStates {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl A11yStates {
    pub fn to_names(self) -> Vec<&'static str> {
        let mut names = Vec::new();
        if self.contains(Self::CHECKED) {
            names.push("checked");
        }
        if self.contains(Self::MIXED) {
            names.push("mixed");
        }
        if self.contains(Self::SELECTED) {
            names.push("selected");
        }
        if self.contains(Self::EXPANDED) {
            names.push("expanded");
        }
        if self.contains(Self::DISABLED) {
            names.push("disabled");
        }
        if self.contains(Self::INVALID) {
            names.push("invalid");
        }
        if self.contains(Self::READONLY) {
            names.push("readonly");
        }
        if self.contains(Self::MODAL) {
            names.push("modal");
        }
        if self.contains(Self::BUSY) {
            names.push("busy");
        }
        names
    }
}

/// Host / OS environment facts exposed to the platform style engine.
#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct HostEnv {
    #[cfg_attr(feature = "wasmtime", component(name = "prefers-dark"))]
    pub prefers_dark: bool,
    #[cfg_attr(feature = "wasmtime", component(name = "prefers-reduced-motion"))]
    pub prefers_reduced_motion: bool,
    #[cfg_attr(feature = "wasmtime", component(name = "prefers-high-contrast"))]
    pub prefers_high_contrast: bool,
    #[cfg_attr(feature = "wasmtime", component(name = "is-mac"))]
    pub is_mac: bool,
    #[cfg_attr(feature = "wasmtime", component(name = "text-scale"))]
    pub text_scale: f32,
}

impl Default for HostEnv {
    fn default() -> Self {
        Self {
            prefers_dark: false,
            prefers_reduced_motion: false,
            prefers_high_contrast: false,
            is_mac: cfg!(target_os = "macos"),
            text_scale: 1.0,
        }
    }
}

/// What a shaped run occupies at some width.
#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct Measured {
    pub width: f32,
    pub height: f32,
    /// Distance from the top of the run to the first line's baseline.
    pub baseline: f32,
}

/// The space a solve offers on one axis.
#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(variant))]
pub enum Available {
    #[cfg_attr(feature = "wasmtime", component(name = "definite"))]
    Definite(f32),
    #[cfg_attr(feature = "wasmtime", component(name = "min-content"))]
    MinContent,
    #[cfg_attr(feature = "wasmtime", component(name = "max-content"))]
    MaxContent,
}

/// One question a solve asks about a leaf.
#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct MeasureRequest {
    #[cfg_attr(feature = "wasmtime", component(name = "known-width"))]
    pub known_width: Option<f32>,
    #[cfg_attr(feature = "wasmtime", component(name = "known-height"))]
    pub known_height: Option<f32>,
    #[cfg_attr(feature = "wasmtime", component(name = "available-width"))]
    pub available_width: Available,
    #[cfg_attr(feature = "wasmtime", component(name = "available-height"))]
    pub available_height: Available,
}

/// What a node holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    /// Sized by its own box and by its children, which it lays out by flex.
    Box(Flex),
    /// A run registered with the text engine.
    Text(u32),
    /// Intrinsic fixed aspect/dimensions (decoded bitmap image or vector viewBox).
    Intrinsic(Size),
}

/// One node of a tree given in pre-order. Index 0 is the root; a node's
/// children are the `child_count` entries starting at `first_child`.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub own_box: OwnBox,
    pub content: Content,
    pub first_child: u32,
    pub child_count: u32,
}

/// A rectangular or rounded-rectangle clip region.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ClipRect {
    pub rect: Rect,
    pub radii: Corners,
}

impl ClipRect {
    pub const fn rect(rect: Rect) -> Self {
        Self {
            rect,
            radii: Corners::all(0.0),
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Quad {
    pub bounds: Rect,
    pub background: Option<Color>,
    pub border_color: Option<Color>,
    pub border_colors: Option<BorderColors>,
    pub border_width: f32,
    pub border_widths: Option<Edges>,
    pub corner_radius: f32,
    pub corner_radii: Option<Corners>,
    pub opacity: f32,
    pub shadow: Option<Shadow>,
    pub outline: Option<Outline>,
}

impl Quad {
    pub fn plain(bounds: Rect, background: Color) -> Self {
        Self {
            bounds,
            background: Some(background),
            border_color: None,
            border_colors: None,
            border_width: 0.0,
            border_widths: None,
            corner_radius: 0.0,
            corner_radii: None,
            opacity: 1.0,
            shadow: None,
            outline: None,
        }
    }

    pub fn effective_border_widths(&self) -> Edges {
        self.border_widths
            .unwrap_or_else(|| Edges::all(self.border_width))
    }

    pub fn effective_border_colors(&self) -> BorderColors {
        match self.border_colors {
            Some(bc) => BorderColors {
                top: bc.top.or(self.border_color),
                right: bc.right.or(self.border_color),
                bottom: bc.bottom.or(self.border_color),
                left: bc.left.or(self.border_color),
            },
            None => BorderColors {
                top: self.border_color,
                right: self.border_color,
                bottom: self.border_color,
                left: self.border_color,
            },
        }
    }

    pub fn effective_corner_radii(&self) -> Corners {
        self.corner_radii
            .unwrap_or_else(|| Corners::all(self.corner_radius))
    }
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct TextSpan {
    pub start: u32,
    pub end: u32,
    pub color: Option<Color>,
    pub weight: Option<u16>,
    pub italic: Option<bool>,
    #[cfg_attr(feature = "wasmtime", component(name = "font-family"))]
    pub font_family: Option<String>,
    pub underline: Option<bool>,
    pub strikethrough: Option<bool>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum DecorationUnderline {
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "none"))]
    None,
    #[cfg_attr(feature = "wasmtime", component(name = "solid"))]
    Solid,
    #[cfg_attr(feature = "wasmtime", component(name = "dashed"))]
    Dashed,
    #[cfg_attr(feature = "wasmtime", component(name = "wavy"))]
    Wavy,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum DecorationLayer {
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "behind-text"))]
    BehindText,
    #[cfg_attr(feature = "wasmtime", component(name = "over-text"))]
    OverText,
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct RangeDecoration {
    pub start: u32,
    pub end: u32,
    pub background: Option<Color>,
    #[cfg_attr(feature = "wasmtime", component(name = "border-color"))]
    pub border_color: Option<Color>,
    #[cfg_attr(feature = "wasmtime", component(name = "border-width"))]
    pub border_width: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "corner-radius"))]
    pub corner_radius: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "underline-style"))]
    pub underline_style: DecorationUnderline,
    #[cfg_attr(feature = "wasmtime", component(name = "underline-color"))]
    pub underline_color: Option<Color>,
    pub layer: DecorationLayer,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct TextRange {
    pub start: u32,
    pub end: u32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum CaretStyle {
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "bar"))]
    Bar,
    #[cfg_attr(feature = "wasmtime", component(name = "block"))]
    Block,
    #[cfg_attr(feature = "wasmtime", component(name = "underline"))]
    Underline,
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct TextCaret {
    pub offset: u32,
    pub style: CaretStyle,
    pub color: Color,
}

#[derive(Copy, Clone, Debug, PartialEq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Copy, Clone, Debug, PartialEq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct QuadCurve {
    pub cx: f32,
    pub cy: f32,
    pub x: f32,
    pub y: f32,
}

#[derive(Copy, Clone, Debug, PartialEq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct CubicCurve {
    pub c1x: f32,
    pub c1y: f32,
    pub c2x: f32,
    pub c2y: f32,
    pub x: f32,
    pub y: f32,
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(variant))]
pub enum PathCmd {
    #[cfg_attr(feature = "wasmtime", component(name = "move-to"))]
    MoveTo(Point),
    #[cfg_attr(feature = "wasmtime", component(name = "line-to"))]
    LineTo(Point),
    #[cfg_attr(feature = "wasmtime", component(name = "quad-to"))]
    QuadTo(QuadCurve),
    #[cfg_attr(feature = "wasmtime", component(name = "cubic-to"))]
    CubicTo(CubicCurve),
    #[cfg_attr(feature = "wasmtime", component(name = "close"))]
    Close,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(variant))]
pub enum PathData {
    #[cfg_attr(feature = "wasmtime", component(name = "commands"))]
    Commands(Vec<PathCmd>),
    #[cfg_attr(feature = "wasmtime", component(name = "svg"))]
    Svg(String),
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum FillRule {
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "non-zero"))]
    NonZero,
    #[cfg_attr(feature = "wasmtime", component(name = "even-odd"))]
    EvenOdd,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum LineCap {
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "butt"))]
    Butt,
    #[cfg_attr(feature = "wasmtime", component(name = "round"))]
    Round,
    #[cfg_attr(feature = "wasmtime", component(name = "square"))]
    Square,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum LineJoin {
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "miter"))]
    Miter,
    #[cfg_attr(feature = "wasmtime", component(name = "round"))]
    Round,
    #[cfg_attr(feature = "wasmtime", component(name = "bevel"))]
    Bevel,
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(variant))]
pub enum VectorPaint {
    #[cfg_attr(feature = "wasmtime", component(name = "current-color"))]
    CurrentColor(f32),
    #[cfg_attr(feature = "wasmtime", component(name = "solid"))]
    Solid(Color),
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct VectorStroke {
    pub paint: VectorPaint,
    pub width: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "line-cap"))]
    pub line_cap: LineCap,
    #[cfg_attr(feature = "wasmtime", component(name = "line-join"))]
    pub line_join: LineJoin,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct VectorLayer {
    pub path: PathData,
    pub fill: Option<VectorPaint>,
    pub stroke: Option<VectorStroke>,
    #[cfg_attr(feature = "wasmtime", component(name = "fill-rule"))]
    pub fill_rule: FillRule,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct VectorGraphic {
    #[cfg_attr(feature = "wasmtime", component(name = "view-box"))]
    pub view_box: Rect,
    pub layers: Vec<VectorLayer>,
    pub color: Color,
    pub opacity: f32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum ImageFit {
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "contain"))]
    Contain,
    #[cfg_attr(feature = "wasmtime", component(name = "cover"))]
    Cover,
    #[cfg_attr(feature = "wasmtime", component(name = "fill"))]
    Fill,
    #[cfg_attr(feature = "wasmtime", component(name = "none"))]
    None,
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct ImageContent {
    pub image: u32,
    pub fit: ImageFit,
    pub opacity: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "corner-radius"))]
    pub corner_radius: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "corner-radii"))]
    pub corner_radii: Option<Corners>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum OverlayTier {
    #[cfg_attr(feature = "wasmtime", component(name = "drawer"))]
    Drawer,
    #[cfg_attr(feature = "wasmtime", component(name = "dialog"))]
    Dialog,
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "popover"))]
    Popover,
    #[cfg_attr(feature = "wasmtime", component(name = "menu"))]
    Menu,
    #[cfg_attr(feature = "wasmtime", component(name = "toast"))]
    Toast,
    #[cfg_attr(feature = "wasmtime", component(name = "tooltip"))]
    Tooltip,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum Placement {
    #[cfg_attr(feature = "wasmtime", component(name = "top-start"))]
    TopStart,
    #[cfg_attr(feature = "wasmtime", component(name = "top-center"))]
    TopCenter,
    #[cfg_attr(feature = "wasmtime", component(name = "top-end"))]
    TopEnd,
    #[default]
    #[cfg_attr(feature = "wasmtime", component(name = "bottom-start"))]
    BottomStart,
    #[cfg_attr(feature = "wasmtime", component(name = "bottom-center"))]
    BottomCenter,
    #[cfg_attr(feature = "wasmtime", component(name = "bottom-end"))]
    BottomEnd,
    #[cfg_attr(feature = "wasmtime", component(name = "left-start"))]
    LeftStart,
    #[cfg_attr(feature = "wasmtime", component(name = "left-center"))]
    LeftCenter,
    #[cfg_attr(feature = "wasmtime", component(name = "left-end"))]
    LeftEnd,
    #[cfg_attr(feature = "wasmtime", component(name = "right-start"))]
    RightStart,
    #[cfg_attr(feature = "wasmtime", component(name = "right-center"))]
    RightCenter,
    #[cfg_attr(feature = "wasmtime", component(name = "right-end"))]
    RightEnd,
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct OverlayAnchor {
    pub target: u32,
    pub placement: Placement,
    #[cfg_attr(feature = "wasmtime", component(name = "main-offset"))]
    pub main_offset: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "cross-offset"))]
    pub cross_offset: f32,
    pub flip: bool,
    pub shift: bool,
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct OverlaySpec {
    pub tier: OverlayTier,
    pub anchor: Option<OverlayAnchor>,
    pub modal: bool,
    #[cfg_attr(feature = "wasmtime", component(name = "scrim-color"))]
    pub scrim_color: Option<Color>,
    #[cfg_attr(feature = "wasmtime", component(name = "dismiss-on-outside"))]
    pub dismiss_on_outside: bool,
    #[cfg_attr(feature = "wasmtime", component(name = "dismiss-on-escape"))]
    pub dismiss_on_escape: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum OverlayDismissReason {
    #[cfg_attr(feature = "wasmtime", component(name = "outside-click"))]
    OutsideClick,
    #[cfg_attr(feature = "wasmtime", component(name = "escape"))]
    Escape,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct OverlayDismiss {
    pub id: u32,
    pub reason: OverlayDismissReason,
}

/// One resolved vector layer ready for rasterization.
#[derive(Clone, Debug, PartialEq)]
pub struct PaintedVectorLayer {
    pub path: Arc<BezPath>,
    pub fill: Option<VectorPaint>,
    pub stroke: Option<VectorStroke>,
    pub fill_rule: FillRule,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VectorCmd {
    pub bounds: Rect,
    pub view_box: Rect,
    pub color: Color,
    pub opacity: f32,
    pub layers: Vec<PaintedVectorLayer>,
}

#[derive(Clone, Debug)]
pub struct ImageCmd {
    pub image: u32,
    pub pixmap: Arc<Pixmap>,
    pub bounds: Rect,
    pub fit: ImageFit,
    pub opacity: f32,
    pub corner_radius: f32,
    pub corner_radii: Option<Corners>,
}

impl PartialEq for ImageCmd {
    fn eq(&self, other: &Self) -> bool {
        self.image == other.image
            && self.bounds == other.bounds
            && self.fit == other.fit
            && self.opacity == other.opacity
            && self.corner_radius == other.corner_radius
            && self.corner_radii == other.corner_radii
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DecorationCmd {
    pub bounds: Rect,
    pub background: Option<Color>,
    pub border_color: Option<Color>,
    pub border_width: f32,
    pub corner_radius: f32,
    pub underline_style: DecorationUnderline,
    pub underline_color: Option<Color>,
    pub opacity: f32,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Glyphs {
    pub run: u32,
    pub x: f32,
    pub y: f32,
    pub opacity: f32,
}

/// Uniform scale + translation transform in logical viewport coordinates:
/// `(x, y) -> (x * scale + tx, y * scale + ty)`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ScaleTransform {
    pub tx: f32,
    pub ty: f32,
    pub scale: f32,
}

impl Default for ScaleTransform {
    fn default() -> Self {
        Self::identity()
    }
}

impl ScaleTransform {
    pub const fn identity() -> Self {
        Self {
            tx: 0.0,
            ty: 0.0,
            scale: 1.0,
        }
    }

    pub fn is_identity(self) -> bool {
        (self.scale - 1.0).abs() <= 1e-4 && self.tx.abs() <= 1e-4 && self.ty.abs() <= 1e-4
    }

    /// Compose `self` outside a local uniform scale centered at design-space `(ox, oy)`.
    pub fn compose_local(self, ox: f32, oy: f32, local_scale: f32) -> Self {
        let s = if local_scale.is_finite() && local_scale > 0.0 {
            local_scale.max(0.01)
        } else {
            1.0
        };
        if (s - 1.0).abs() <= 1e-4 {
            return self;
        }
        Self {
            tx: self.tx + self.scale * ox * (1.0 - s),
            ty: self.ty + self.scale * oy * (1.0 - s),
            scale: self.scale * s,
        }
    }

    pub fn map_point(self, x: f32, y: f32) -> (f32, f32) {
        (x * self.scale + self.tx, y * self.scale + self.ty)
    }

    pub fn inv_point(self, x: f32, y: f32) -> (f32, f32) {
        let inv = 1.0 / self.scale.max(0.01);
        ((x - self.tx) * inv, (y - self.ty) * inv)
    }

    pub fn map_rect(self, r: Rect) -> Rect {
        if self.is_identity() {
            return r;
        }
        Rect {
            x: r.x * self.scale + self.tx,
            y: r.y * self.scale + self.ty,
            width: r.width * self.scale,
            height: r.height * self.scale,
        }
    }

    pub fn map_clip(self, clip: ClipRect) -> ClipRect {
        if self.is_identity() {
            return clip;
        }
        ClipRect {
            rect: self.map_rect(clip.rect),
            radii: Corners {
                top_left: clip.radii.top_left * self.scale,
                top_right: clip.radii.top_right * self.scale,
                bottom_right: clip.radii.bottom_right * self.scale,
                bottom_left: clip.radii.bottom_left * self.scale,
            },
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct RenderNodeMetrics {
    #[cfg_attr(feature = "wasmtime", component(name = "design-bounds"))]
    pub design_bounds: Rect,
    #[cfg_attr(feature = "wasmtime", component(name = "visual-bounds"))]
    pub visual_bounds: Rect,
    pub margin: Edges,
    pub padding: Edges,
    #[cfg_attr(feature = "wasmtime", component(name = "border-widths"))]
    pub border_widths: Edges,
    #[cfg_attr(feature = "wasmtime", component(name = "corner-radii"))]
    pub corner_radii: Corners,
    pub axis: Axis,
    pub gap: f32,
    pub scale: f32,
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct TextMetrics {
    pub width: f32,
    pub height: f32,
    pub baseline: f32,
    pub ascent: f32,
    pub descent: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "cap-height"))]
    pub cap_height: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "x-height"))]
    pub x_height: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "line-height"))]
    pub line_height: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "first-line-x"))]
    pub first_line_x: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "first-line-y"))]
    pub first_line_y: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Quad(Quad),
    Glyphs(Glyphs),
    PushClip(ClipRect),
    PopClip,
    PushTransform(ScaleTransform),
    PopTransform,
    Vector(VectorCmd),
    Image(ImageCmd),
    Decoration(DecorationCmd),
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct FrameEvent {
    /// Milliseconds on a monotonic clock since the window opened.
    #[cfg_attr(feature = "wasmtime", component(name = "time-ms"))]
    pub time_ms: f64,
    pub width: u32,
    pub height: u32,
    /// Physical pixels per logical pixel.
    pub scale: f32,
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct PointerEvent {
    pub x: f32,
    pub y: f32,
    pub button: u8,
    pub down: bool,
}
