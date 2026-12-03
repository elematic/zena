//! `zenafx:host/events`: what the pointer did, and which nodes hear about it.
//!
//! A component cannot hand the host a function, so a listener is data: a kind
//! of event, a scope, a phase, and an id for the stream its events go to. The
//! host keeps listeners on the nodes of [`super::scene::Scene`], which turns
//! each [`PointerInput`] from the window into the [`Delivery`]s to make. The
//! loader then makes them, writing one event to a listener's stream per
//! [`Call`].
//!
//! "Events: input, and what a widget reports" in `docs/design/zenafx-ui.md`.

#[cfg(feature = "wasmtime")]
use wasmtime::component::{ComponentType, Lift, Lower};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum PointerKind {
    #[cfg_attr(feature = "wasmtime", component(name = "down"))]
    Down,
    #[cfg_attr(feature = "wasmtime", component(name = "up"))]
    Up,
    #[cfg_attr(feature = "wasmtime", component(name = "move"))]
    Move,
    /// The target is now inside the listener's scope and was not before.
    #[cfg_attr(feature = "wasmtime", component(name = "enter"))]
    Enter,
    /// The target was inside the listener's scope and no longer is.
    #[cfg_attr(feature = "wasmtime", component(name = "leave"))]
    Leave,
    /// An active pointer capture or press was cancelled.
    #[cfg_attr(feature = "wasmtime", component(name = "cancel"))]
    Cancel,
}

/// Which targets a listener hears. The target of a pointer event is the node
/// painted last under the pointer.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum Scope {
    /// Only when the listening node is the target.
    #[cfg_attr(feature = "wasmtime", component(name = "node"))]
    Node,
    /// When the listening node or any node beneath it is the target.
    #[cfg_attr(feature = "wasmtime", component(name = "subtree"))]
    Subtree,
    /// As `Subtree`, and only while the pointer is captured for the target.
    #[cfg_attr(feature = "wasmtime", component(name = "captured"))]
    Captured,
}

/// When a listener is offered a `down`, `up` or `move`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(enum))]
#[repr(u8)]
pub enum Phase {
    /// After the target, walking up to the root.
    #[cfg_attr(feature = "wasmtime", component(name = "bubble"))]
    Bubble,
    /// Before the target, walking down from the root.
    #[cfg_attr(feature = "wasmtime", component(name = "intercept"))]
    Intercept,
}

/// The keys held with another key or pointer event.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub meta: bool,
}

/// One event as one listener receives it.
#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct PointerEvent {
    pub kind: PointerKind,
    /// Measured from the top left corner of the listening node's box, so a
    /// component does not learn where its nodes sit in the window.
    pub x: f32,
    pub y: f32,
    pub button: u8,
    pub modifiers: Modifiers,
    #[cfg_attr(feature = "wasmtime", component(name = "click-count"))]
    pub click_count: u8,
}

/// A registration: what a node hears, and which stream hears it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Listener {
    pub kind: PointerKind,
    pub scope: Scope,
    pub phase: Phase,
    /// Names the stream this listener's events are written to. The scene
    /// gives it no other meaning.
    pub id: u32,
}

/// What the window saw the pointer do, in window coordinates.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum PointerInput {
    Moved {
        x: f32,
        y: f32,
    },
    Button {
        x: f32,
        y: f32,
        button: u8,
        down: bool,
    },
    /// The scroll wheel turned, or two fingers moved on a touchpad, with the
    /// pointer at `x`, `y`. `dx` and `dy` are how far to scroll, in the same
    /// units as a position: positive is further right and further down.
    Wheel {
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    },
    /// The pointer left the window.
    Left,
    /// An active pointer capture or press was cancelled (e.g. window lost focus).
    Cancel,
}

/// One event for one listener.
#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct Call {
    pub listener: u32,
    pub event: PointerEvent,
}

/// The calls one input leads to, in the order to make them.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct Delivery {
    pub calls: Vec<Call>,
    /// Whether a listener can stop the delivery, which makes the calls
    /// sequential: each waits for the answer to the one before. True for
    /// `down`, `up` and `move`, which travel a path. False for `enter` and
    /// `leave`, where each call reports a change to that listener's own scope
    /// and another listener's answer says nothing about this one.
    #[cfg_attr(feature = "wasmtime", component(name = "stops-when-handled"))]
    pub stops_when_handled: bool,
}

/// A key going down or coming up, named as the W3C's keyboard events name
/// it. The window makes one from what the platform reports, and a listener
/// receives it unchanged: a key has no position to measure from a node.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct KeyEvent {
    pub down: bool,
    /// What the key means: a character, or a name such as `Enter`.
    pub key: String,
    /// Which key it is on the keyboard: `KeyA`, `Space`.
    pub code: String,
    pub modifiers: Modifiers,
    pub repeat: bool,
    /// The text this key press types, when it types any.
    pub text: Option<String>,
}

/// A registration for the keyboard: which leg of a key's journey a node
/// hears it on, and which stream hears it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct KeyListener {
    pub phase: Phase,
    pub id: u32,
}

/// The listeners one key reaches, in the order to offer it to them, each
/// waiting for the answer of the one before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyDelivery {
    pub event: KeyEvent,
    pub listeners: Vec<u32>,
}

/// What the scene itself does with a key that no listener stopped.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum KeyDefault {
    /// Nothing.
    None,
    /// Move the focus to the next node that can have it, or the one before.
    MoveFocus { backwards: bool },
    /// Select all the text in the window that can be selected.
    SelectAll,
}

impl KeyEvent {
    /// What the scene does with this key unless a listener prevents it.
    ///
    /// `Tab` going down moves the focus, and back with `Shift`. With another
    /// modifier it is some other shortcut, such as the platform's window
    /// switcher, and moves nothing. Control or Meta with `a` selects all the
    /// window's text, which a text field prevents by selecting its own.
    pub fn default_action(&self) -> KeyDefault {
        let m = self.modifiers;
        if !self.down {
            KeyDefault::None
        } else if self.key == "Tab" && !m.control && !m.alt && !m.meta {
            KeyDefault::MoveFocus { backwards: m.shift }
        } else if self.is_shortcut('a') {
            KeyDefault::SelectAll
        } else {
            KeyDefault::None
        }
    }

    /// Whether this is `letter` going down with Control or Meta held and not
    /// Alt: the shape of the shortcuts for the clipboard and for selecting
    /// everything, on every platform. The letter is given in lower case.
    pub fn is_shortcut(&self, letter: char) -> bool {
        let m = self.modifiers;
        let mut typed = self.key.chars();
        let is_letter = typed
            .next()
            .is_some_and(|c| c.to_ascii_lowercase() == letter)
            && typed.next().is_none();
        self.down && (m.control || m.meta) && !m.alt && is_letter
    }
}
