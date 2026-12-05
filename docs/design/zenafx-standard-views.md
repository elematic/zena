# ZenaFX Standard Views

## Status

Proposal, since built in part. `packages/zenafx-ui` is a library of views
with most of the ones listed here and more, and a node has a role. The
`activate` event is not built. This document has not been brought up to date
with the library: where the two differ, the library is what exists.

It asks for four decisions:

1. The host has capabilities and no views. It does not know what a button
   or a heading is. See [What the host provides](#what-the-host-provides).
2. What a node means to assistive technology is a role, a name and some
   state on the node, and not the type of the view that made it. See
   [Roles](#roles).
3. A standard set of views is a Zena package beside the host's interface,
   compiled into each component that uses it. See
   [The package](#the-package).
4. The set is the list under [The standard views](#the-standard-views).

[The word for a view](#the-word-for-a-view) says why the word is "view".

## Overview

A ZenaFX window has two programs in it. The **host** is the Rust process: it
holds the tree of nodes, lays it out, paints it and reads input. A
**component** is the application, a WebAssembly component that describes the
tree through the interface in `packages/zenafx/wit/zenafx.wit`. A **view** is
a class in the component with a template for its nodes, as
[zenafx-view-authoring.md](./zenafx-view-authoring.md) describes.

Three things call for a standard set of views.

- **Text and controls that agree.** Two views written by different people
  should set a heading in the same size and move through a list of tabs with
  the same keys. A rule cannot reach into another view
  ([Where rules attach](./zenafx-styles.md#where-rules-attach)), so the two
  agree by being built from the same parts.
- **A document format.** A format in the manner of HTML needs a fixed list of
  things a document can name: a heading, a paragraph, a link, an image.
- **Accessibility without asking for it.** A button that says it is a button,
  can be reached by `Tab` and is pressed by a space should be what an author
  gets by writing `Button`.

The proposal is three layers. The host gives every node the same abilities.
The standard views are a small library over those abilities. An application,
or another library of views, is built from the standard views and from nodes
of its own.

## Terms

- **Node**: one item in the tree the host holds.
- **View**: a class in a component, with a template that describes its
  nodes.
- **Standard view**: a view in the library this document proposes.
- **Capability**: something the host does for any node that asks: scroll it,
  give it the focus, keep a caret in it.
- **Role**: what a node is to assistive technology, such as a button or a
  heading.

## What the host provides

The host's part is capabilities. Each is a property or a field of a node, or
a call on one, and any view can use it.

| Capability                                    | State                                                                     |
| --------------------------------------------- | ------------------------------------------------------------------------- |
| Boxes laid out by flex                        | built                                                                     |
| Text in one style                             | built                                                                     |
| Text in several styles, links                 | proposed in [zenafx-text-flow.md](./zenafx-text-flow.md)                  |
| State styles for hovered, pressed and focused | built                                                                     |
| Rules, properties that inherit, themes        | proposed in [zenafx-styles.md](./zenafx-styles.md)                        |
| Pointer and key listeners, pointer capture    | built                                                                     |
| The focus, moved by `Tab` and by a press      | built                                                                     |
| Scrolling                                     | built                                                                     |
| A cursor for a node                           | built                                                                     |
| A caret and a selection in a text field       | built                                                                     |
| Selecting any text, copying and pasting       | built                                                                     |
| Roles for assistive technology                | proposed here, under [Roles](#roles)                                      |
| One event for pressing a control              | proposed here, under [Activation](#activation)                            |
| Images                                        | not designed                                                              |
| Menus, dialogs and tooltips above other nodes | sketched in [Drawing outside a box](./zenafx-ui.md#drawing-outside-a-box) |

The host has no views because a view in the host cannot be changed
without a new host, and because each choice a view makes would need an
option in the interface: what `Enter` does in a text field, which characters
it accepts, how a value is shown. `examples/zenafx/input/` is a text field
whose editing is in Zena for that reason. The host does the parts that need
what only it has: where the glyphs are, where the pointer is, what the
platform's clipboard holds.

### Activation

A button is pressed by the pointer, by `Enter` and by a space. Today a view
listens for all three itself, as `examples/zenafx/disclosure/` does. Every
control needs this, and platforms differ in the details, such as whether a
space acts when the key goes down or when it comes up.

The proposal is one event, `activate`, that the host sends to a node that can
have the focus when it is pressed in any of those ways. A view listens for
it and for nothing else. The same event is what assistive technology sends
when a person asks it to press a control.

## Roles

HTML gives an element its meaning by its type: a `<button>` is a button. An
application that built a button from a `<div>` then had no way to say so, and
ARIA was added to say it with an attribute. The meaning and the type had been
two things all along.

Here the meaning is on the node from the start.

```wit
enum role {
  /// Nothing to assistive technology beyond what is in it.
  none,
  heading, paragraph, list, list-item, quote, code,
  link, image,
  button, checkbox, radio, text-input, slider, select,
  tab-list, tab, tab-panel, dialog,
}

record node-def {
  // ... its layout, its style and the rest
  role: role,
  /// What assistive technology calls the node, when its own text does not
  /// say: "Close" on a button that shows a cross.
  name: option<string>,
}
```

The list is a sketch. A heading also needs its level, and a slider its value
and range.

A node's state reaches assistive technology through facts. A checkbox is
checked, a row is selected and a control is disabled by a fact the component
sets, as [Facts](./zenafx-styles.md#facts) describes. For the states assistive
technology knows, the host gives the keys: `checked`, `selected`, `expanded`,
`disabled`. A component that sets `checked` on a node changes its style, by
whatever rules test the fact, and what a screen reader says of it, in one
write.

The host builds the tree that assistive technology reads from the tree of
nodes it holds, and hands it to the platform through AccessKit, as
[AccessKit](./zenafx-libraries-and-examples.md#accesskit) describes. A
component supplies the role, the name and the facts. It is told nothing about
who is reading.

A standard view sets its own role, so an author who writes `Button` has said
`button`. A view that is not built from standard views sets a role on its
node itself.

## The standard views

A view is in the set for one of two reasons. A document format needs to
name it. Or nearly every application needs it and it should behave the same
in all of them.

**Text.** Each is a flow container, in the sense of
[zenafx-text-flow.md](./zenafx-text-flow.md), with a role and a style.

| View                  | Role                |
| --------------------- | ------------------- |
| `Heading`, of a level | `heading`           |
| `Paragraph`           | `paragraph`         |
| `Quote`               | `quote`             |
| `List`, `ListItem`    | `list`, `list-item` |
| `CodeBlock`           | `code`              |

**In a line.** Each is a span or a box in a line.

| View                 | Role    |
| -------------------- | ------- |
| `Emphasis`, `Strong` | `none`  |
| `Code`               | `code`  |
| `Link`               | `link`  |
| `Image`              | `image` |

**Controls.**

| View        | Role         | A prototype today         |
| ----------- | ------------ | ------------------------- |
| `Button`    | `button`     | `examples/zenafx/button/` |
| `Checkbox`  | `checkbox`   |                           |
| `Radio`     | `radio`      |                           |
| `TextInput` | `text-input` | `examples/zenafx/input/`  |
| `Select`    | `select`     |                           |
| `Slider`    | `slider`     |                           |

**Containers.**

| View         | Role                           | A prototype today             |
| ------------ | ------------------------------ | ----------------------------- |
| `ScrollView` | `none`                         | `examples/zenafx/scroll/`     |
| `Disclosure` | `button` on its summary        | `examples/zenafx/disclosure/` |
| `Tabs`       | `tab-list`, `tab`, `tab-panel` |                               |
| `Dialog`     | `dialog`                       |                               |

A table of data, a date picker and an editor for rich text are not in the
set. An application needs one of them only sometimes, and each can be a
library built from these.

### How the standard views are styled

A standard view comes with rules for its own nodes: a heading's size, a button's
fill, a ring round what has the focus.

The values in those rules are properties of a theme: a scale of text sizes, a
unit of spacing, a few colours. They inherit, as
[Inheritance](./zenafx-styles.md#inheritance) describes, and each standard
view declares the theme's own value as a default. An application that sets
them at its root changes every standard view in the window, those its own
views use and those anyone else's do.

That is how text is the same across views that know nothing of each other.
Both use `Heading`. `Heading` reads its size from the theme. The theme is set
once, above both.

## The package

The standard views are a Zena package, kept in this repository beside
`packages/zenafx`. The classes every view is built on, which were in
`examples/zenafx/framework.zena` when this was written, become a package too,
and the standard views depend on it.

The package is compiled into each component that uses it. An application can
take a new version of the standard views with the host it already has, and a
host can change without the standard views changing.

**Other languages.** A component written in Rust cannot use a Zena package.
It needs the standard views written again in Rust. What keeps the two alike is how
much the host does: the focus, activation, text input, selection, scrolling
and roles are the same for both. A theme's properties and a stylesheet are
data, and both can use the same ones.

**A document format.** An importer for a format in the manner of HTML makes a
view for each thing the document names, and adds the flow containers that
[What a flow container holds](./zenafx-text-flow.md#what-a-flow-container-holds)
leaves to it. The list of standard views is the list of things such a
document can say.

## The word for a view

The class an author writes is a **view**. `View` is the class it extends in
`packages/zenafx-ui`.

The earlier documents and the interface said "widget", which suits a button
and reads oddly for a paragraph or an emphasised word. This document once
proposed "element" for all of them. "View" is what SwiftUI, UIKit and Android
call the same thing, and it reads as well for a paragraph as for a button.
"Component" is taken by WebAssembly.

"Element" is kept for two other things. A document format will call the
things it names elements whatever the code calls them, and an importer makes
a view for each. In `packages/zenafx-ui` a `HostElement` describes one node
of a template: a `Box`, a `Flow`, a `Text`.

"Node" is the word for an item in the host's tree. "Widget" is still used
where a document describes another toolkit that calls its own things widgets.

## Alternatives considered

- **Views in the host**, as a browser implements `<input>` and `<select>`.
  Every language gets them and they are the same everywhere. A change to one
  needs a new host. Each choice a view makes becomes an option in the
  interface. And the host would hold a second kind of thing beside nodes.
- **Meaning from the type of a view.** A role would not be needed if the
  host knew which view made a node. That is HTML's arrangement before ARIA,
  and it fails in the same place: a view that is not one of the standard
  ones has no way to say what it is.
- **The standard views as one component that others share.** One copy would
  serve every component in a window, in any language. A view across a
  boundary between components needs one component to place nodes inside
  another's tree, which
  [Interior and content](./zenafx-ui.md#interior-and-content) designs and
  nothing builds, and each call to a standard view would cross that boundary.
- **No standard set.** Each library of views would bring its own heading
  and its own button. Text would differ between them, and a document format
  would have nothing to map to.

## Build order

1. Roles and names on nodes, and the tree for assistive technology in the
   host. [AccessKit](./zenafx-libraries-and-examples.md#accesskit) gives the
   reason to do this before more views are written: a field added to
   `node-def` later touches every template.
2. The classes every view is built on, moved from the examples into a
   package.
3. `Button` and `TextInput`, from the examples, with `activate`.
4. The text views and the views in a line, as
   [Build order](./zenafx-text-flow.md#build-order) in the text flow design
   allows.
5. A theme, once [zenafx-styles.md](./zenafx-styles.md) has properties that
   inherit.
6. The remaining controls and containers.

## Open questions

- **Which states the host names.** `checked`, `selected`, `expanded` and
  `disabled` are a start. ARIA has many more.
- **A reader across components.** A parent cannot read its child's nodes, and
  a screen reader has to read both.
  [zenafx-libraries-and-examples.md](./zenafx-libraries-and-examples.md)
  already asks this.
- **What `activate` does on a link, a checkbox and a tab.** Each could be left
  to its view, or the host could do more for a role it knows.
- **Names for the packages.**
