//! End-to-end integration tests for the ZenaFX platform style engine
//! (`docs/design/zenafx-styles.md`) running inside `platform.wasm` over
//! `RenderCore`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use wasmtime::{Config, Engine};
use zenafx::loader::{GuestScene, PlatformRuntime, TemplateDef, TemplateRef, engine};
use zenafx::loader::style::{
    AttributeKind, BuiltinProperty, Condition, ConditionUpdate, Declaration, HostAttribute,
    PropertyDef,
    PropertyUpdate, RangeTest, Reach, Rule, StyleKey, StyleValue, StylesheetDef, ValueType,
    WatcherUpdate,
};
use zenafx::ui::events::{KeyEvent, Modifiers, PointerInput};
use zenafx::ui::scene::{Cursor, NodeDef, NodeStyle, TextContent};
use zenafx::ui::surface::Scene;
use zenafx::ui::types::{
    Align, Axis, BoxStyle, Color, Command, Flex, FrameEvent, HostEnv, Justify, Layout, Length,
    Overflow, OwnBox, Quad, Size, TextStyle,
};

fn platform_wasm_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("out/platform.wasm")
}

fn new_runtime() -> PlatformRuntime {
    let mut config = Config::new();
    config.wasm_component_model(true);
    let engine = Engine::new(&config).expect("wasmtime engine");
    PlatformRuntime::load(&engine, &platform_wasm_path()).expect("load platform.wasm")
}

fn color(r: f32, g: f32, b: f32) -> Color {
    Color { r, g, b, a: 1.0 }
}

fn plain_box(width: Length, height: Length) -> NodeDef {
    NodeDef {
        own_box: OwnBox {
            width,
            height,
            shrink: 0.0,
            ..OwnBox::default()
        },
        layout: Layout::Flex(Flex {
            axis: Axis::Column,
            justify_content: Justify::Start,
            align_items: Align::Start,
            gap: 0.0,
            ..Flex::default()
        }),
        style: NodeStyle::Nothing,
        first_child: 0,
        child_count: 0,
        is_slot: false,
        cursor: None,
        focusable: false,
        editable: false,
        unselectable: false,
        semantics: None,
    }
}

fn slot_def() -> NodeDef {
    NodeDef {
        is_slot: true,
        ..plain_box(Length::Auto, Length::Auto)
    }
}

fn text_def(content: &str) -> NodeDef {
    NodeDef {
        style: NodeStyle::Text(TextContent {
            content: content.to_string(),
            style: TextStyle {
                family: "system-ui".to_string(),
                size: 16.0,
                weight: 400,
                italic: false,
                color: color(0.0, 0.0, 0.0),
                ..TextStyle::default()
            },
        }),
        ..plain_box(Length::Auto, Length::Auto)
    }
}

fn quads(cmds: &[Command]) -> Vec<Quad> {
    cmds.iter()
        .filter_map(|c| match c {
            Command::Quad(q) => Some(*q),
            _ => None,
        })
        .collect()
}

fn decl(property: StyleKey, value: StyleValue) -> Declaration {
    Declaration {
        property,
        value,
        is_default: false,
    }
}

fn default_decl(property: StyleKey, value: StyleValue) -> Declaration {
    Declaration {
        property,
        value,
        is_default: true,
    }
}

#[test]
fn combining_conditional_properties_and_dynamic_cursor() {
    let mut rt = new_runtime();
    let root = rt.root().unwrap();

    let base_bg = color(0.2, 0.2, 0.2);
    let hover_bg = color(0.3, 0.5, 0.9);
    let press_border = color(0.9, 0.2, 0.2);

    rt.render(
        root,
        TemplateRef::Fresh(TemplateDef {
            id: 1,
            nodes: vec![plain_box(Length::Px(120.0), Length::Px(48.0))],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();

    // Base background + grab cursor; hovered changes background; pressed adds border + grabbing cursor.
    rt.define_stylesheet(StylesheetDef {
        id: 1,
        conditions: vec![
            Condition::Flag(StyleKey::Host(HostAttribute::Hovered)),
            Condition::Flag(StyleKey::Host(HostAttribute::Pressed)),
        ],
        rules: vec![
            Rule {
                when: None,
                then: vec![
                    decl(
                        StyleKey::Builtin(BuiltinProperty::Background),
                        StyleValue::Color(base_bg),
                    ),
                    decl(
                        StyleKey::Builtin(BuiltinProperty::Cursor),
                        StyleValue::Keyword(15), // Grab
                    ),
                ],
            },
            Rule {
                when: Some(0), // hovered
                then: vec![decl(
                    StyleKey::Builtin(BuiltinProperty::Background),
                    StyleValue::Color(hover_bg),
                )],
            },
            Rule {
                when: Some(1), // pressed
                then: vec![
                    decl(
                        StyleKey::Builtin(BuiltinProperty::BorderColor),
                        StyleValue::Color(press_border),
                    ),
                    decl(
                        StyleKey::Builtin(BuiltinProperty::BorderWidth),
                        StyleValue::Number(3.0),
                    ),
                    decl(
                        StyleKey::Builtin(BuiltinProperty::Cursor),
                        StyleValue::Keyword(16), // Grabbing
                    ),
                ],
            },
        ],
    })
    .unwrap();
    assert!(rt.attach_stylesheet(root, 0, 1, Reach::Node).unwrap());

    let area = Size {
        width: 300.0,
        height: 200.0,
    };

    // Resting state: base background, no border.
    let q = quads(&rt.draw(area).unwrap());
    assert_eq!(q.len(), 1);
    assert_eq!(q[0].background, Some(base_bg));
    assert_eq!(q[0].border_width, 0.0);

    // Move pointer over box -> hover_bg + Grab cursor.
    let (_, redraw) = rt
        .pointer(PointerInput::Moved { x: 40.0, y: 20.0 })
        .unwrap();
    assert!(redraw);
    assert_eq!(rt.core().lock().unwrap().cursor(), Cursor::Grab);
    let q = quads(&rt.draw(area).unwrap());
    assert_eq!(q[0].background, Some(hover_bg));
    assert_eq!(q[0].border_width, 0.0);

    // Press while hovered -> BOTH hover_bg AND press_border combine property-by-property,
    // and cursor switches to Grabbing.
    let (_, redraw) = rt
        .pointer(PointerInput::Button {
            x: 40.0,
            y: 20.0,
            button: 0,
            down: true,
        })
        .unwrap();
    assert!(redraw);
    assert_eq!(rt.core().lock().unwrap().cursor(), Cursor::Grabbing);
    let q = quads(&rt.draw(area).unwrap());
    assert_eq!(q[0].background, Some(hover_bg));
    assert_eq!(q[0].border_color, Some(press_border));
    assert_eq!(q[0].border_width, 3.0);

    // Release -> stays hovered (hover_bg), border cleared, cursor back to Grab.
    let (_, redraw) = rt
        .pointer(PointerInput::Button {
            x: 40.0,
            y: 20.0,
            button: 0,
            down: false,
        })
        .unwrap();
    assert!(redraw);
    assert_eq!(rt.core().lock().unwrap().cursor(), Cursor::Grab);
    let q = quads(&rt.draw(area).unwrap());
    assert_eq!(q[0].background, Some(hover_bg));
    assert_eq!(q[0].border_width, 0.0);
}

#[test]
fn custom_properties_defaults_inheritance_and_cycle_safety() {
    let mut rt = new_runtime();
    let page = rt.root().unwrap();

    let accent = rt
        .define_property(PropertyDef {
            kind: ValueType::Color,
            inherits: true,
        })
        .unwrap();
    let button_fill = rt
        .define_property(PropertyDef {
            kind: ValueType::Color,
            inherits: true,
        })
        .unwrap();
    let cyc_a = rt
        .define_property(PropertyDef {
            kind: ValueType::Color,
            inherits: false,
        })
        .unwrap();
    let cyc_b = rt
        .define_property(PropertyDef {
            kind: ValueType::Color,
            inherits: false,
        })
        .unwrap();

    // Tree: page -> slot -> card -> slot -> button
    let mut page_box = plain_box(Length::Px(400.0), Length::Px(300.0));
    page_box.first_child = 1;
    page_box.child_count = 1;
    rt.render(
        page,
        TemplateRef::Fresh(TemplateDef {
            id: 1,
            nodes: vec![page_box, slot_def()],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();
    let card = rt.content(page, 0, 1).unwrap().unwrap()[0];

    let mut card_box = plain_box(Length::Px(200.0), Length::Px(150.0));
    card_box.first_child = 1;
    card_box.child_count = 1;
    rt.render(
        card,
        TemplateRef::Fresh(TemplateDef {
            id: 2,
            nodes: vec![card_box, slot_def()],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();
    let button = rt.content(card, 0, 1).unwrap().unwrap()[0];
    rt.render(
        button,
        TemplateRef::Fresh(TemplateDef {
            id: 3,
            nodes: vec![plain_box(Length::Px(100.0), Length::Px(40.0))],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();

    let gray = color(0.5, 0.5, 0.5);
    let blue = color(0.1, 0.4, 0.9);
    let red = color(0.9, 0.1, 0.1);
    let purple = color(0.6, 0.2, 0.8);

    // Card sets a default accent (gray); Button sets its own default accent (blue),
    // default button_fill: use(accent), and ordinary background: use(button_fill).
    rt.set_declarations(
        card,
        0,
        vec![default_decl(StyleKey::Custom(accent), StyleValue::Color(gray))],
    )
    .unwrap();
    rt.set_declarations(
        button,
        0,
        vec![
            default_decl(StyleKey::Custom(accent), StyleValue::Color(blue)),
            default_decl(
                StyleKey::Custom(button_fill),
                StyleValue::UseProp(StyleKey::Custom(accent)),
            ),
            decl(
                StyleKey::Builtin(BuiltinProperty::Background),
                StyleValue::UseProp(StyleKey::Custom(button_fill)),
            ),
            // Mutual cycle must resolve cleanly to None without hanging.
            decl(
                StyleKey::Custom(cyc_a),
                StyleValue::UseProp(StyleKey::Custom(cyc_b)),
            ),
            decl(
                StyleKey::Custom(cyc_b),
                StyleValue::UseProp(StyleKey::Custom(cyc_a)),
            ),
        ],
    )
    .unwrap();

    let area = Size {
        width: 400.0,
        height: 300.0,
    };

    // 1. No root theme -> Button's nearest default (blue) wins over Card's default (gray).
    assert_eq!(
        rt.resolved_property(button, 0, StyleKey::Builtin(BuiltinProperty::Background))
            .unwrap(),
        Some(StyleValue::Color(blue))
    );
    assert_eq!(
        rt.resolved_property(button, 0, StyleKey::Custom(cyc_a))
            .unwrap(),
        None
    );
    let q = quads(&rt.draw(area).unwrap());
    assert_eq!(q.last().unwrap().background, Some(blue));

    // 2. Ordinary declaration of `accent` on Page beats both Card's and Button's defaults!
    rt.set_declarations(
        page,
        0,
        vec![decl(StyleKey::Custom(accent), StyleValue::Color(red))],
    )
    .unwrap();
    let q = quads(&rt.draw(area).unwrap());
    assert_eq!(q.last().unwrap().background, Some(red));

    // 3. Theme overriding `button_fill` directly colors buttons specifically.
    rt.set_declarations(
        page,
        0,
        vec![
            decl(StyleKey::Custom(accent), StyleValue::Color(red)),
            decl(StyleKey::Custom(button_fill), StyleValue::Color(purple)),
        ],
    )
    .unwrap();
    let q = quads(&rt.draw(area).unwrap());
    assert_eq!(q.last().unwrap().background, Some(purple));

    // 4. Clearing Page's theme reverts Button to its own default (blue).
    rt.set_declarations(page, 0, vec![]).unwrap();
    let q = quads(&rt.draw(area).unwrap());
    assert_eq!(q.last().unwrap().background, Some(blue));
}

#[test]
fn text_properties_and_user_select_inherit_through_slots() {
    let mut rt = new_runtime();
    let root = rt.root().unwrap();

    let mut root_box = plain_box(Length::Px(300.0), Length::Px(100.0));
    root_box.first_child = 1;
    root_box.child_count = 1;
    rt.render(
        root,
        TemplateRef::Fresh(TemplateDef {
            id: 1,
            nodes: vec![root_box, slot_def()],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();
    let label = rt.content(root, 0, 1).unwrap().unwrap()[0];
    rt.render(
        label,
        TemplateRef::Fresh(TemplateDef {
            id: 2,
            nodes: vec![text_def("Inherited")],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();

    let gold = color(0.95, 0.75, 0.1);
    rt.set_declarations(
        root,
        0,
        vec![
            decl(
                StyleKey::Builtin(BuiltinProperty::TextColor),
                StyleValue::Color(gold),
            ),
            decl(
                StyleKey::Builtin(BuiltinProperty::TextSize),
                StyleValue::Number(24.0),
            ),
            decl(
                StyleKey::Builtin(BuiltinProperty::UserSelect),
                StyleValue::Keyword(1), // none (unselectable)
            ),
        ],
    )
    .unwrap();

    assert_eq!(
        rt.resolved_property(label, 0, StyleKey::Builtin(BuiltinProperty::TextColor))
            .unwrap(),
        Some(StyleValue::Color(gold))
    );
    assert_eq!(
        rt.resolved_property(label, 0, StyleKey::Builtin(BuiltinProperty::TextSize))
            .unwrap(),
        Some(StyleValue::Number(24.0))
    );
    assert_eq!(
        rt.resolved_property(label, 0, StyleKey::Builtin(BuiltinProperty::UserSelect))
            .unwrap(),
        Some(StyleValue::Keyword(1))
    );
}

#[test]
fn custom_facts_boolean_combinators_and_scoped_under_within() {
    let mut rt = new_runtime();
    let root = rt.root().unwrap();

    let f_card = rt.define_attribute(AttributeKind::Flag).unwrap();
    let f_selected = rt.define_attribute(AttributeKind::Flag).unwrap();
    let f_disabled = rt.define_attribute(AttributeKind::Flag).unwrap();

    // Interior: root(0) -> card(1) -> inner(2) -> deep(3)
    let mut n0 = plain_box(Length::Px(300.0), Length::Px(200.0));
    n0.first_child = 1;
    n0.child_count = 1;
    let mut n1 = plain_box(Length::Px(200.0), Length::Px(150.0));
    n1.first_child = 2;
    n1.child_count = 1;
    let mut n2 = plain_box(Length::Px(120.0), Length::Px(80.0));
    n2.first_child = 3;
    n2.child_count = 1;
    let n3 = plain_box(Length::Px(60.0), Length::Px(30.0));

    rt.render(
        root,
        TemplateRef::Fresh(TemplateDef {
            id: 1,
            nodes: vec![n0, n1, n2, n3],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();

    let direct_col = color(0.1, 0.8, 0.2);
    let active_col = color(0.2, 0.3, 0.9);

    // Conditions table (post-order):
    // 0: flag(f_card)
    // 1: under(0)              -- direct child of card
    // 2: within(0)             -- any descendant of card
    // 3: flag(f_selected)
    // 4: flag(f_disabled)
    // 5: negate(4)
    // 6: all([2, 3, 5])        -- descendant of card && selected && !disabled
    rt.define_stylesheet(StylesheetDef {
        id: 10,
        conditions: vec![
            Condition::Flag(StyleKey::Custom(f_card)),
            Condition::Under(0),
            Condition::Within(0),
            Condition::Flag(StyleKey::Custom(f_selected)),
            Condition::Flag(StyleKey::Custom(f_disabled)),
            Condition::Negate(4),
            Condition::All(vec![2, 3, 5]),
        ],
        rules: vec![
            Rule {
                when: Some(1),
                then: vec![decl(
                    StyleKey::Builtin(BuiltinProperty::Background),
                    StyleValue::Color(direct_col),
                )],
            },
            Rule {
                when: Some(6),
                then: vec![decl(
                    StyleKey::Builtin(BuiltinProperty::Background),
                    StyleValue::Color(active_col),
                )],
            },
        ],
    })
    .unwrap();
    assert!(rt.attach_stylesheet(root, 0, 10, Reach::Scope).unwrap());
    assert!(rt.set_flag(root, 1, f_card, true).unwrap());

    // `inner` (2) is directly under `card` (1) -> direct_col.
    assert_eq!(
        rt.resolved_property(root, 2, StyleKey::Builtin(BuiltinProperty::Background))
            .unwrap(),
        Some(StyleValue::Color(direct_col))
    );
    // `deep` (3) is a grandchild of `card`, NOT directly under it -> None.
    assert_eq!(
        rt.resolved_property(root, 3, StyleKey::Builtin(BuiltinProperty::Background))
            .unwrap(),
        None
    );

    // Select `deep` (3): matches `within(card) && selected && !disabled` -> active_col.
    assert!(rt.set_flag(root, 3, f_selected, true).unwrap());
    assert_eq!(
        rt.resolved_property(root, 3, StyleKey::Builtin(BuiltinProperty::Background))
            .unwrap(),
        Some(StyleValue::Color(active_col))
    );

    // Disable `deep` (3): `negate(disabled)` becomes false -> background reverts to None.
    assert!(rt.set_flag(root, 3, f_disabled, true).unwrap());
    assert_eq!(
        rt.resolved_property(root, 3, StyleKey::Builtin(BuiltinProperty::Background))
            .unwrap(),
        None
    );
}

#[test]
fn widget_boundary_isolation_and_projected_slot_scope() {
    let mut rt = new_runtime();
    let page = rt.root().unwrap();

    let f_mark = rt.define_attribute(AttributeKind::Flag).unwrap();
    let f_card_host = rt.define_attribute(AttributeKind::Flag).unwrap();

    // Page -> slot(0) -> Card
    let mut page_box = plain_box(Length::Px(400.0), Length::Px(300.0));
    page_box.first_child = 1;
    page_box.child_count = 1;
    rt.render(
        page,
        TemplateRef::Fresh(TemplateDef {
            id: 1,
            nodes: vec![page_box, slot_def()],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();
    let card = rt.content(page, 0, 1).unwrap().unwrap()[0];

    // Card interior: card(0) -> [card_title(1), card_slot(2)]
    let mut card_box = plain_box(Length::Px(250.0), Length::Px(150.0));
    card_box.first_child = 1;
    card_box.child_count = 2;
    rt.render(
        card,
        TemplateRef::Fresh(TemplateDef {
            id: 2,
            nodes: vec![
                card_box,
                plain_box(Length::Px(100.0), Length::Px(20.0)),
                slot_def(),
            ],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();

    // Page projects a detached Label into Card's slot 0, owned by Page's scope.
    let label = rt.create_node().unwrap();
    rt.render(
        label,
        TemplateRef::Fresh(TemplateDef {
            id: 3,
            nodes: vec![text_def("Projected")],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();
    assert!(rt.set_scope_owner(label, page).unwrap());
    assert!(rt.set_slot(card, 0, vec![label]).unwrap());

    let page_accent = color(0.1, 0.5, 0.9);
    let card_bg = color(0.8, 0.2, 0.3);
    let card_ink = color(0.9, 0.85, 0.2);

    // Page scope stylesheet:
    // - sets `border-width: 4` on `f_card_host` (should win over Card's own `border-width: 1`!)
    // - sets `background: page_accent` on `f_mark` (should style `label`, NOT `card_title`!)
    rt.define_stylesheet(StylesheetDef {
        id: 20,
        conditions: vec![
            Condition::Flag(StyleKey::Custom(f_card_host)),
            Condition::Flag(StyleKey::Custom(f_mark)),
        ],
        rules: vec![
            Rule {
                when: Some(0),
                then: vec![decl(
                    StyleKey::Builtin(BuiltinProperty::BorderWidth),
                    StyleValue::Number(4.0),
                )],
            },
            Rule {
                when: Some(1),
                then: vec![decl(
                    StyleKey::Builtin(BuiltinProperty::Background),
                    StyleValue::Color(page_accent),
                )],
            },
        ],
    })
    .unwrap();

    // Card scope stylesheet:
    // - sets `border-width: 1` on `f_card_host`
    // - sets `background: card_bg` on `f_mark` (should style `card_title`, NOT projected `label`!)
    // - sets inheriting `text-color: card_ink` on `f_card_host` (MUST inherit to `label`!)
    rt.define_stylesheet(StylesheetDef {
        id: 21,
        conditions: vec![
            Condition::Flag(StyleKey::Custom(f_card_host)),
            Condition::Flag(StyleKey::Custom(f_mark)),
        ],
        rules: vec![
            Rule {
                when: Some(0),
                then: vec![
                    decl(
                        StyleKey::Builtin(BuiltinProperty::BorderWidth),
                        StyleValue::Number(1.0),
                    ),
                    decl(
                        StyleKey::Builtin(BuiltinProperty::TextColor),
                        StyleValue::Color(card_ink),
                    ),
                ],
            },
            Rule {
                when: Some(1),
                then: vec![decl(
                    StyleKey::Builtin(BuiltinProperty::Background),
                    StyleValue::Color(card_bg),
                )],
            },
        ],
    })
    .unwrap();

    assert!(rt.attach_stylesheet(page, 0, 20, Reach::Scope).unwrap());
    assert!(rt.attach_stylesheet(card, 0, 21, Reach::Scope).unwrap());

    assert!(rt.set_flag(card, 0, f_card_host, true).unwrap());
    assert!(rt.set_flag(card, 1, f_mark, true).unwrap()); // card's interior box
    assert!(rt.set_flag(label, 0, f_mark, true).unwrap()); // projected label

    // 1. On Card's outer node, Page's scope rules come after Card's own rules -> border-width = 4.0.
    assert_eq!(
        rt.resolved_property(card, 0, StyleKey::Builtin(BuiltinProperty::BorderWidth))
            .unwrap(),
        Some(StyleValue::Number(4.0))
    );

    // 2. Inside Card's interior, Page's stylesheet does NOT penetrate -> card_title gets card_bg.
    assert_eq!(
        rt.resolved_property(card, 1, StyleKey::Builtin(BuiltinProperty::Background))
            .unwrap(),
        Some(StyleValue::Color(card_bg))
    );

    // 3. Projected Label is in Page's scope, NOT Card's -> background is page_accent (not card_bg)...
    assert_eq!(
        rt.resolved_property(label, 0, StyleKey::Builtin(BuiltinProperty::Background))
            .unwrap(),
        Some(StyleValue::Color(page_accent))
    );
    // ...yet inheriting properties STILL cross widget boundaries from Card -> Label!
    assert_eq!(
        rt.resolved_property(label, 0, StyleKey::Builtin(BuiltinProperty::TextColor))
            .unwrap(),
        Some(StyleValue::Color(card_ink))
    );
}

#[test]
fn responsive_size_fact_inheritance_and_single_frame_relayout() {
    let mut rt = new_runtime();
    let root = rt.root().unwrap();

    let panel_width = rt
        .define_property(PropertyDef {
            kind: ValueType::Number,
            inherits: true,
        })
        .unwrap();

    // root(0, 100%x100%) -> container(1) -> [childA(2, 100x40), childB(3, 100x40)]
    let mut n0 = plain_box(Length::Percent(100.0), Length::Percent(100.0));
    n0.first_child = 1;
    n0.child_count = 1;
    let mut n1 = plain_box(Length::Percent(100.0), Length::Auto);
    n1.first_child = 2;
    n1.child_count = 2;
    let mut n2 = plain_box(Length::Px(100.0), Length::Px(40.0));
    n2.style = NodeStyle::Fill(BoxStyle {
        background: Some(color(0.2, 0.4, 0.8)),
        ..BoxStyle::default()
    });
    let mut n3 = plain_box(Length::Px(100.0), Length::Px(40.0));
    n3.style = NodeStyle::Fill(BoxStyle {
        background: Some(color(0.8, 0.4, 0.2)),
        ..BoxStyle::default()
    });

    rt.render(
        root,
        TemplateRef::Fresh(TemplateDef {
            id: 1,
            nodes: vec![n0, n1, n2, n3],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();

    // Root publishes its measured width as inheriting property `panel_width`.
    rt.set_declarations(
        root,
        0,
        vec![decl(
            StyleKey::Custom(panel_width),
            StyleValue::UseAttribute(StyleKey::Host(HostAttribute::Width)),
        )],
    )
    .unwrap();

    // Container switches to horizontal row with gap=20 when inherited `panel_width >= 600`.
    rt.define_stylesheet(StylesheetDef {
        id: 30,
        conditions: vec![Condition::Range(RangeTest {
            key: StyleKey::Custom(panel_width),
            min: Some(600.0),
            min_inclusive: true,
            max: None,
            max_inclusive: false,
        })],
        rules: vec![Rule {
            when: Some(0),
            then: vec![
                decl(
                    StyleKey::Builtin(BuiltinProperty::Axis),
                    StyleValue::Keyword(0), // Row
                ),
                decl(
                    StyleKey::Builtin(BuiltinProperty::Gap),
                    StyleValue::Number(20.0),
                ),
            ],
        }],
    })
    .unwrap();
    assert!(rt.attach_stylesheet(root, 1, 30, Reach::Node).unwrap());

    // Wide frame (800x400): settles in the SAME draw() call -> side-by-side!
    let wide_quads = quads(
        &rt.draw(Size {
            width: 800.0,
            height: 400.0,
        })
        .unwrap(),
    );
    assert_eq!(wide_quads.len(), 2);
    assert_eq!(wide_quads[0].bounds.x, 0.0);
    assert_eq!(wide_quads[0].bounds.y, 0.0);
    assert_eq!(wide_quads[1].bounds.x, 120.0); // 100 + 20 gap
    assert_eq!(wide_quads[1].bounds.y, 0.0);

    // Narrow frame (400x400): settles in the SAME draw() call -> stacked column!
    let narrow_quads = quads(
        &rt.draw(Size {
            width: 400.0,
            height: 400.0,
        })
        .unwrap(),
    );
    assert_eq!(narrow_quads.len(), 2);
    assert_eq!(narrow_quads[0].bounds.x, 0.0);
    assert_eq!(narrow_quads[0].bounds.y, 0.0);
    assert_eq!(narrow_quads[1].bounds.x, 0.0);
    assert_eq!(narrow_quads[1].bounds.y, 40.0);
}

#[test]
fn scroll_fact_and_slot_index_fact() {
    let mut rt = new_runtime();
    let root = rt.root().unwrap();

    // Scrollable box (200x100) containing a slot with three 100px-tall items (300px total).
    let mut scroller = plain_box(Length::Px(200.0), Length::Px(100.0));
    scroller.own_box.overflow_y = Overflow::Scroll;
    scroller.first_child = 1;
    scroller.child_count = 1;
    rt.render(
        root,
        TemplateRef::Fresh(TemplateDef {
            id: 1,
            nodes: vec![scroller, slot_def()],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();

    let first_col = color(0.9, 0.5, 0.1);
    let scrolled_border = color(0.1, 0.1, 0.1);

    // Scroller gains a border once scrolled at least 20px.
    rt.define_stylesheet(StylesheetDef {
        id: 40,
        conditions: vec![Condition::Range(RangeTest {
            key: StyleKey::Host(HostAttribute::ScrollY),
            min: Some(20.0),
            min_inclusive: true,
            max: None,
            max_inclusive: false,
        })],
        rules: vec![Rule {
            when: Some(0),
            then: vec![
                decl(
                    StyleKey::Builtin(BuiltinProperty::BorderColor),
                    StyleValue::Color(scrolled_border),
                ),
                decl(
                    StyleKey::Builtin(BuiltinProperty::BorderWidth),
                    StyleValue::Number(2.0),
                ),
            ],
        }],
    })
    .unwrap();
    assert!(rt.attach_stylesheet(root, 0, 40, Reach::Node).unwrap());

    // Scoped rule highlighting the first child of the slot (`index == 0`).
    rt.define_stylesheet(StylesheetDef {
        id: 41,
        conditions: vec![Condition::Range(RangeTest {
            key: StyleKey::Host(HostAttribute::Index),
            min: Some(0.0),
            min_inclusive: true,
            max: Some(0.0),
            max_inclusive: true,
        })],
        rules: vec![Rule {
            when: Some(0),
            then: vec![decl(
                StyleKey::Builtin(BuiltinProperty::Background),
                StyleValue::Color(first_col),
            )],
        }],
    })
    .unwrap();
    assert!(rt.attach_stylesheet(root, 0, 41, Reach::Scope).unwrap());

    let mut kids = Vec::new();
    for i in 0..3 {
        let kid = rt.create_node().unwrap();
        rt.render(
            kid,
            TemplateRef::Fresh(TemplateDef {
                id: 100 + i,
                nodes: vec![plain_box(Length::Px(200.0), Length::Px(100.0))],
                bindings: vec![],
            }),
            vec![],
        )
        .unwrap();
        kids.push(kid);
    }
    assert!(rt.set_slot(root, 0, kids.clone()).unwrap());

    // Verify `index == 0` styles kids[0] and not kids[1].
    assert_eq!(
        rt.resolved_property(kids[0], 0, StyleKey::Builtin(BuiltinProperty::Background))
            .unwrap(),
        Some(StyleValue::Color(first_col))
    );
    assert_eq!(
        rt.resolved_property(kids[1], 0, StyleKey::Builtin(BuiltinProperty::Background))
            .unwrap(),
        None
    );

    // Reorder via `set_slot`: now kids[2] is at index 0!
    assert!(rt.set_slot(root, 0, vec![kids[2], kids[0], kids[1]]).unwrap());
    assert_eq!(
        rt.resolved_property(kids[2], 0, StyleKey::Builtin(BuiltinProperty::Background))
            .unwrap(),
        Some(StyleValue::Color(first_col))
    );
    assert_eq!(
        rt.resolved_property(kids[0], 0, StyleKey::Builtin(BuiltinProperty::Background))
            .unwrap(),
        None
    );

    // Draw initial frame so layout computes scroll reach (200px).
    let area = Size {
        width: 200.0,
        height: 100.0,
    };
    let _ = rt.draw(area).unwrap();
    assert_eq!(
        rt.resolved_property(root, 0, StyleKey::Builtin(BuiltinProperty::BorderWidth))
            .unwrap(),
        Some(StyleValue::Number(0.0))
    );

    // Scroll by 10px (< 20): still no border.
    let _ = rt
        .pointer(PointerInput::Wheel {
            x: 50.0,
            y: 50.0,
            dx: 0.0,
            dy: 10.0,
        })
        .unwrap();
    assert_eq!(
        rt.resolved_property(root, 0, StyleKey::Builtin(BuiltinProperty::BorderWidth))
            .unwrap(),
        Some(StyleValue::Number(0.0))
    );

    // Scroll another 15px (total 25px >= 20): border activates immediately!
    let (_, redraw) = rt
        .pointer(PointerInput::Wheel {
            x: 50.0,
            y: 50.0,
            dx: 0.0,
            dy: 15.0,
        })
        .unwrap();
    assert!(redraw);
    assert_eq!(
        rt.resolved_property(root, 0, StyleKey::Builtin(BuiltinProperty::BorderWidth))
            .unwrap(),
        Some(StyleValue::Number(2.0))
    );
}

#[test]
fn condition_and_property_watchers_fire_only_on_transitions() {
    let mut rt = new_runtime();
    let root = rt.root().unwrap();

    let accent = rt
        .define_property(PropertyDef {
            kind: ValueType::Color,
            inherits: true,
        })
        .unwrap();
    let panel_width = rt
        .define_property(PropertyDef {
            kind: ValueType::Number,
            inherits: true,
        })
        .unwrap();

    let mut root_box = plain_box(Length::Percent(100.0), Length::Percent(100.0));
    root_box.first_child = 1;
    root_box.child_count = 1;
    rt.render(
        root,
        TemplateRef::Fresh(TemplateDef {
            id: 1,
            nodes: vec![root_box, slot_def()],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();

    let child = rt.create_node().unwrap();
    rt.render(
        child,
        TemplateRef::Fresh(TemplateDef {
            id: 2,
            nodes: vec![plain_box(Length::Px(50.0), Length::Px(50.0))],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();
    assert!(rt.set_slot(root, 0, vec![child]).unwrap());

    let c1 = color(0.1, 0.2, 0.8);
    let c2 = color(0.8, 0.2, 0.1);
    rt.set_declarations(
        root,
        0,
        vec![
            decl(StyleKey::Custom(accent), StyleValue::Color(c1)),
            decl(
                StyleKey::Custom(panel_width),
                StyleValue::UseAttribute(StyleKey::Host(HostAttribute::Width)),
            ),
        ],
    )
    .unwrap();

    // First draw at 800x400 so `panel_width` is 800.
    let _ = rt
        .draw(Size {
            width: 800.0,
            height: 400.0,
        })
        .unwrap();

    // Watch `panel_width >= 600` on `child` (watcher 1) and `accent` on `child` (watcher 2).
    let init_wide = rt
        .watch_condition(
            child,
            0,
            1,
            vec![Condition::Range(RangeTest {
                key: StyleKey::Custom(panel_width),
                min: Some(600.0),
                min_inclusive: true,
                max: None,
                max_inclusive: false,
            })],
            0,
        )
        .unwrap();
    assert_eq!(init_wide, Some(true));

    let init_accent = rt
        .watch_property(child, 0, 2, StyleKey::Custom(accent))
        .unwrap();
    assert_eq!(init_accent, Some(StyleValue::Color(c1)));
    assert!(rt.take_watcher_updates().unwrap().is_empty());

    // Resize within the wide interval (800 -> 720 -> 610): ZERO watcher updates!
    let _ = rt
        .draw(Size {
            width: 720.0,
            height: 400.0,
        })
        .unwrap();
    let _ = rt
        .draw(Size {
            width: 610.0,
            height: 400.0,
        })
        .unwrap();
    assert!(rt.take_watcher_updates().unwrap().is_empty());

    // Cross the 600px threshold (610 -> 550): ONE condition update `holds: false`!
    let _ = rt
        .draw(Size {
            width: 550.0,
            height: 400.0,
        })
        .unwrap();
    assert_eq!(
        rt.take_watcher_updates().unwrap(),
        vec![WatcherUpdate::Condition(ConditionUpdate {
            watcher: 1,
            holds: false,
        })]
    );

    // Switch theme accent on root -> ONE property update!
    rt.set_declarations(
        root,
        0,
        vec![
            decl(StyleKey::Custom(accent), StyleValue::Color(c2)),
            decl(
                StyleKey::Custom(panel_width),
                StyleValue::UseAttribute(StyleKey::Host(HostAttribute::Width)),
            ),
        ],
    )
    .unwrap();
    assert_eq!(
        rt.take_watcher_updates().unwrap(),
        vec![WatcherUpdate::Property(PropertyUpdate {
            watcher: 2,
            value: Some(StyleValue::Color(c2)),
        })]
    );

    // Unwatch watcher 2, then drop `child` -> only watcher 1 emits `Ended(1)`.
    rt.unwatch(2).unwrap();
    assert!(rt.drop_node(child).unwrap());
    assert_eq!(
        rt.take_watcher_updates().unwrap(),
        vec![WatcherUpdate::Ended(1)]
    );
}

fn wait_for_writes(scene: &GuestScene, at_least: u32) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while scene.writes() < at_least {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for writes >= {at_least} (got {})",
            scene.writes()
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn drawn_text(scene: &GuestScene, cmds: &[Command]) -> Vec<String> {
    let text = scene.text();
    let text = text.lock().unwrap();
    cmds.iter()
        .filter_map(|c| match c {
            Command::Glyphs(g) => text.get(g.run).map(|r| r.content().to_owned()),
            _ => None,
        })
        .collect()
}

/// Full three-layer stack test: guest `styles.wasm` -> `platform.wasm` -> `RenderCore`.
/// Verifies theme inheritance, hover + selected property combining, responsive
/// single-frame relayout, and `watch-condition` stream updates only on threshold crossings.
#[test]
fn guest_styles_component_end_to_end() {
    let wasm = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("out/styles.wasm");
    assert!(
        wasm.exists(),
        "{} is missing; build it with `zena build ./packages/zenafx:build:styles`",
        wasm.display()
    );
    let eng = engine(false).expect("engine");
    let mut app = GuestScene::load(&eng, &wasm).expect("load styles.wasm");

    let accent = color(0.18, 0.42, 0.92);
    let selected = color(0.12, 0.72, 0.36);
    let hover_border = color(0.95, 0.45, 0.10);

    let draw_at = |app: &mut GuestScene, width: u32, height: u32| {
        app.frame(FrameEvent {
            time_ms: 0.0,
            width,
            height,
            scale: 1.0,
        })
    };

    // 1. Wide frame (800x400): tiles lay out horizontally (120 + 16 gap = 136) with theme accent.
    let writes_before_wide = app.writes();
    let cmds = draw_at(&mut app, 800, 400);
    let qs = quads(&cmds);
    assert_eq!(qs.len(), 3, "page + 2 tiles");
    assert_eq!(qs[1].background, Some(accent));
    assert_eq!(qs[1].bounds.x, 0.0);
    assert_eq!(qs[2].bounds.x, 136.0);
    assert_eq!(qs[2].bounds.y, 0.0);

    // Wait for `watch-condition` stream to deliver `Wide` and update the text label.
    wait_for_writes(&app, writes_before_wide + 1);
    let cmds = draw_at(&mut app, 800, 400);
    assert_eq!(drawn_text(&app, &cmds), vec!["Wide".to_string()]);

    // 2. Resizing within the wide interval (800 -> 700 -> 620) wakes no guest code.
    let writes_steady = app.writes();
    let _ = draw_at(&mut app, 700, 400);
    let _ = draw_at(&mut app, 620, 400);
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(app.writes(), writes_steady);

    // 3. Hover tileA -> orange border added purely in platform.wasm (0 guest writes).
    assert!(app.pointer(PointerInput::Moved { x: 40.0, y: 20.0 }));
    assert_eq!(app.writes(), writes_steady);
    let qs = quads(&draw_at(&mut app, 620, 400));
    assert_eq!(qs[1].background, Some(accent));
    assert_eq!(qs[1].border_color, Some(hover_border));
    assert_eq!(qs[1].border_width, 2.0);

    // 4. Click tileA -> guest toggles `selected` -> turns green WHILE keeping hovered border!
    let _ = app.pointer(PointerInput::Button {
        x: 40.0,
        y: 20.0,
        button: 0,
        down: true,
    });
    wait_for_writes(&app, writes_steady + 1);
    let qs = quads(&draw_at(&mut app, 620, 400));
    assert_eq!(qs[1].background, Some(selected));
    assert_eq!(qs[1].border_color, Some(hover_border));
    assert_eq!(qs[1].border_width, 2.0);

    // 5. Resize across the 600px threshold (620 -> 400): tiles immediately stack vertically
    //    in the SAME frame, and `watch-condition` delivers `Narrow` to update the label!
    let writes_before_narrow = app.writes();
    let qs = quads(&draw_at(&mut app, 400, 400));
    assert_eq!(qs[1].bounds.x, 0.0);
    assert_eq!(qs[1].bounds.y, 0.0);
    assert_eq!(qs[2].bounds.x, 0.0);
    assert_eq!(qs[2].bounds.y, 48.0);

    wait_for_writes(&app, writes_before_narrow + 1);
    let cmds = draw_at(&mut app, 400, 400);
    assert_eq!(drawn_text(&app, &cmds), vec!["Narrow".to_string()]);
}

#[test]
fn host_env_facts_platform_defaults_and_phase1a_style_properties() {
    let mut rt = new_runtime();
    let root = rt.root().unwrap();

    rt.render(
        root,
        TemplateRef::Fresh(TemplateDef {
            id: 1,
            nodes: vec![plain_box(Length::Px(200.0), Length::Px(120.0))],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();

    // Default HostEnv is light mode, text_scale = 1.0, platform FocusRingColor / ColorScheme resolve.
    assert_eq!(
        rt.resolved_property(root, 0, StyleKey::Builtin(BuiltinProperty::ColorScheme))
            .unwrap(),
        Some(StyleValue::Keyword(0))
    );
    let light_ring = match rt
        .resolved_property(root, 0, StyleKey::Builtin(BuiltinProperty::FocusRingColor))
        .unwrap()
    {
        Some(StyleValue::Color(c)) => c,
        other => panic!("expected light FocusRingColor, got {other:?}"),
    };

    // Rule matching `HostAttribute::PrefersDark` & `HostAttribute::Checked` + Phase 1A style properties.
    rt.define_stylesheet(StylesheetDef {
        id: 10,
        conditions: vec![
            Condition::Flag(StyleKey::Host(HostAttribute::PrefersDark)),
            Condition::Flag(StyleKey::Host(HostAttribute::Checked)),
        ],
        rules: vec![
            Rule {
                when: None,
                then: vec![
                    decl(
                        StyleKey::Builtin(BuiltinProperty::MarginTop),
                        StyleValue::Number(12.0),
                    ),
                    decl(
                        StyleKey::Builtin(BuiltinProperty::Opacity),
                        StyleValue::Number(0.5),
                    ),
                    decl(
                        StyleKey::Builtin(BuiltinProperty::OutlineWidth),
                        StyleValue::Number(2.0),
                    ),
                    decl(
                        StyleKey::Builtin(BuiltinProperty::OutlineColor),
                        StyleValue::UseProp(StyleKey::Builtin(BuiltinProperty::FocusRingColor)),
                    ),
                ],
            },
            Rule {
                when: Some(0), // prefers-dark
                then: vec![decl(
                    StyleKey::Builtin(BuiltinProperty::ColorScheme),
                    StyleValue::Keyword(1),
                )],
            },
            Rule {
                when: Some(1), // checked
                then: vec![decl(
                    StyleKey::Builtin(BuiltinProperty::Background),
                    StyleValue::UseProp(StyleKey::Builtin(BuiltinProperty::AccentColor)),
                )],
            },
        ],
    })
    .unwrap();
    assert!(rt.attach_stylesheet(root, 0, 10, Reach::Node).unwrap());

    let area = Size {
        width: 300.0,
        height: 200.0,
    };
    let qs = quads(&rt.draw(area).unwrap());
    assert_eq!(qs.len(), 1);
    assert!((qs[0].opacity - 0.5).abs() < 1e-4);
    assert_eq!(qs[0].outline.unwrap().color, light_ring);

    // Flip host env to dark mode + set standard host attribute `Checked`.
    let events = rt
        .core()
        .lock()
        .unwrap()
        .set_env(HostEnv {
            prefers_dark: true,
            prefers_reduced_motion: true,
            prefers_high_contrast: false,
            is_mac: false,
            text_scale: 1.25,
        });
    assert!(rt.on_core_events(events).unwrap());
    assert!(rt.set_state(root, 0, HostAttribute::Checked, true).unwrap());

    assert_eq!(
        rt.resolved_property(root, 0, StyleKey::Builtin(BuiltinProperty::ColorScheme))
            .unwrap(),
        Some(StyleValue::Keyword(1))
    );
    let dark_accent = match rt
        .resolved_property(root, 0, StyleKey::Builtin(BuiltinProperty::AccentColor))
        .unwrap()
    {
        Some(StyleValue::Color(c)) => c,
        other => panic!("expected dark AccentColor, got {other:?}"),
    };
    let dark_ring = match rt
        .resolved_property(root, 0, StyleKey::Builtin(BuiltinProperty::FocusRingColor))
        .unwrap()
    {
        Some(StyleValue::Color(c)) => c,
        other => panic!("expected dark FocusRingColor, got {other:?}"),
    };
    assert_ne!(dark_ring, light_ring);

    let qs2 = quads(&rt.draw(area).unwrap());
    assert_eq!(qs2[0].background, Some(dark_accent));
    assert_eq!(qs2[0].outline.unwrap().color, dark_ring);

    // Host OS `is_mac` defaults to `cfg!(target_os = "macos")` and updates on set_env.
    assert_eq!(
        rt.resolved_property(root, 0, StyleKey::Host(HostAttribute::IsMac))
            .unwrap(),
        Some(StyleValue::Flag(cfg!(target_os = "macos")))
    );
    let mac_events = rt.core().lock().unwrap().set_env(HostEnv {
        prefers_dark: true,
        prefers_reduced_motion: true,
        prefers_high_contrast: false,
        is_mac: true,
        text_scale: 1.25,
    });
    let _ = rt.on_core_events(mac_events).unwrap();
    assert_eq!(
        rt.resolved_property(root, 0, StyleKey::Host(HostAttribute::IsMac))
            .unwrap(),
        Some(StyleValue::Flag(true))
    );
}

#[test]
fn scale_mark_traversal_metrics_and_forced_states() {
    let mut rt = new_runtime();
    let area = Size {
        width: 500.0,
        height: 300.0,
    };

    let root = rt.root().unwrap();
    let zoom_node = NodeDef {
        own_box: OwnBox {
            padding: zenafx::ui::types::Edges::all(10.0),
            scale: 2.0,
            ..OwnBox::default()
        },
        layout: Layout::Flex(Flex {
            axis: Axis::Column,
            gap: 8.0,
            ..Flex::default()
        }),
        child_count: 2,
        ..plain_box(Length::Auto, Length::Auto)
    };
    let child_box = NodeDef {
        own_box: OwnBox {
            width: Length::Px(80.0),
            height: Length::Px(32.0),
            ..OwnBox::default()
        },
        style: NodeStyle::Fill(BoxStyle {
            background: Some(color(0.2, 0.2, 0.2)),
            ..BoxStyle::default()
        }),
        ..plain_box(Length::Px(80.0), Length::Px(32.0))
    };
    let txt = text_def("Ag");

    rt.render(
        root,
        TemplateRef::Fresh(TemplateDef {
            id: 901,
            nodes: vec![
                NodeDef {
                    first_child: 1,
                    child_count: 1,
                    ..plain_box(Length::Px(500.0), Length::Px(300.0))
                },
                NodeDef {
                    first_child: 2,
                    child_count: 2,
                    ..zoom_node
                },
                child_box,
                txt,
            ],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();

    // Mark & traversal
    assert!(rt.set_mark(root, 1, "zoom".to_string()).unwrap());
    assert!(rt.set_mark(root, 2, "target".to_string()).unwrap());
    assert!(rt.set_mark(root, 3, "label".to_string()).unwrap());

    let zoom_lid = rt.resolve_logical(root, 1).unwrap().unwrap();
    let target_lid = rt.resolve_logical(root, 2).unwrap().unwrap();
    let label_lid = rt.resolve_logical(root, 3).unwrap().unwrap();

    let found = rt
        .find_logical_nodes(root, Some("target".to_string()))
        .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, target_lid);
    assert_eq!(found[0].kind, "box");

    let children = rt.logical_children(zoom_lid).unwrap();
    assert_eq!(children.len(), 2);
    assert_eq!(children[0].mark, "target");
    assert_eq!(children[1].mark, "label");
    assert!(children[1].is_text);

    // Draw & check metrics
    let cmds = rt.draw(area).unwrap();
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Command::PushTransform(t) if (t.scale - 2.0).abs() < 1e-4)),
        "expected PushTransform(2.0)"
    );

    let m = rt
        .logical_node_metrics(target_lid, Some(zoom_lid))
        .unwrap()
        .expect("node metrics");
    assert!((m.bounds.width - 80.0).abs() < 1e-3);
    assert!((m.visual_bounds.width - 80.0).abs() < 1e-3);
    assert!((m.scale - 2.0).abs() < 1e-3);

    let vp_m = rt
        .logical_node_metrics(target_lid, None)
        .unwrap()
        .expect("viewport node metrics");
    assert!((vp_m.visual_bounds.width - 160.0).abs() < 1e-3);
    assert!((vp_m.visual_bounds.height - 64.0).abs() < 1e-3);
    assert!((vp_m.scale - 2.0).abs() < 1e-3);

    let label_m = rt
        .logical_node_metrics(label_lid, None)
        .unwrap()
        .expect("descendant text node metrics");
    assert!((label_m.scale - 2.0).abs() < 1e-3);

    let tm = rt
        .logical_text_metrics(label_lid)
        .unwrap()
        .expect("text metrics");
    assert!(tm.width > 0.0 && tm.height > 0.0 && tm.ascent > 0.0 && tm.cap_height > 0.0);
    assert!(rt.logical_text_metrics(target_lid).unwrap().is_none());

    // Forced pseudo-state (`hovered`) + `BuiltinProperty::{Scale,PaddingLeft,Width}` via stylesheet
    rt.define_stylesheet(StylesheetDef {
        id: 77,
        conditions: vec![Condition::Flag(StyleKey::Host(HostAttribute::Hovered))],
        rules: vec![
            Rule {
                when: Some(0),
                then: vec![
                    decl(
                        StyleKey::Builtin(BuiltinProperty::Background),
                        StyleValue::Color(color(0.9, 0.1, 0.1)),
                    ),
                    decl(
                        StyleKey::Builtin(BuiltinProperty::Scale),
                        StyleValue::Number(1.25),
                    ),
                    decl(
                        StyleKey::Builtin(BuiltinProperty::PaddingLeft),
                        StyleValue::Number(12.0),
                    ),
                    decl(
                        StyleKey::Builtin(BuiltinProperty::Width),
                        StyleValue::Length(Length::Px(104.0)),
                    ),
                ],
            },
        ],
    })
    .unwrap();
    rt.attach_stylesheet(root, 2, 77, Reach::Node).unwrap();
    assert!(rt
        .set_forced_states(root, 0, Some(true), None, None, true)
        .unwrap());
    // Immediately after mutating width/padding/scale and BEFORE calling rt.draw(area),
    // logical_node_metrics must flush ensure_layout and return updated bounds + scale.
    let immediate = rt.logical_node_metrics(target_lid, None).unwrap().unwrap();
    assert!((immediate.scale - 2.5).abs() < 1e-3);
    assert!((immediate.padding.left - 12.0).abs() < 1e-3);
    assert!((immediate.bounds.width - 104.0).abs() < 1e-3);
    assert!((immediate.visual_bounds.width - 260.0).abs() < 1e-3);

    let qs = quads(&rt.draw(area).unwrap());
    assert!(qs.iter().any(|q| q.background == Some(color(0.9, 0.1, 0.1))));
    let scaled_again = rt.logical_node_metrics(target_lid, None).unwrap().unwrap();
    assert!((scaled_again.scale - 2.5).abs() < 1e-3);
}

#[test]
fn focus_visible_tracks_pointer_vs_keyboard_navigation() {
    let mut rt = new_runtime();
    let root = rt.root().unwrap();

    let mut page = plain_box(Length::Px(320.0), Length::Px(140.0));
    page.first_child = 1;
    page.child_count = 2;

    let mut btn1 = plain_box(Length::Px(100.0), Length::Px(36.0));
    btn1.focusable = true;
    let mut btn2 = plain_box(Length::Px(100.0), Length::Px(36.0));
    btn2.focusable = true;

    rt.render(
        root,
        TemplateRef::Fresh(TemplateDef {
            id: 1,
            nodes: vec![page, btn1, btn2],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();

    let rest = color(0.2, 0.2, 0.2);
    let ring = color(0.1, 0.5, 1.0);
    let foc_border = color(0.2, 0.8, 0.4);
    rt.define_stylesheet(StylesheetDef {
        id: 88,
        conditions: vec![
            Condition::Flag(StyleKey::Host(HostAttribute::Focused)),
            Condition::Flag(StyleKey::Host(HostAttribute::FocusVisible)),
        ],
        rules: vec![
            Rule {
                when: None,
                then: vec![
                    decl(
                        StyleKey::Builtin(BuiltinProperty::Background),
                        StyleValue::Color(rest),
                    ),
                    decl(
                        StyleKey::Builtin(BuiltinProperty::OutlineWidth),
                        StyleValue::Number(0.0),
                    ),
                ],
            },
            Rule {
                when: Some(0), // focused
                then: vec![decl(
                    StyleKey::Builtin(BuiltinProperty::BorderColor),
                    StyleValue::Color(foc_border),
                )],
            },
            Rule {
                when: Some(1), // focus-visible
                then: vec![
                    decl(
                        StyleKey::Builtin(BuiltinProperty::OutlineWidth),
                        StyleValue::Number(2.0),
                    ),
                    decl(
                        StyleKey::Builtin(BuiltinProperty::OutlineColor),
                        StyleValue::Color(ring),
                    ),
                ],
            },
        ],
    })
    .unwrap();
    rt.attach_stylesheet(root, 1, 88, Reach::Node).unwrap();
    rt.attach_stylesheet(root, 2, 88, Reach::Node).unwrap();

    let area = Size {
        width: 320.0,
        height: 140.0,
    };
    let has_ring = |qs: &[Quad]| {
        qs.iter()
            .any(|q| q.outline.is_some_and(|o| o.color == ring && o.width == 2.0))
    };

    let q0 = quads(&rt.draw(area).unwrap());
    assert!(!has_ring(&q0));

    // Pointer press on button 1 focuses it (`foc_border`) without `:focus-visible` outline (`ring`).
    let _ = rt
        .pointer(PointerInput::Button {
            x: 20.0,
            y: 16.0,
            button: 0,
            down: true,
        })
        .unwrap();
    let _ = rt
        .pointer(PointerInput::Button {
            x: 20.0,
            y: 16.0,
            button: 0,
            down: false,
        })
        .unwrap();
    // Simulate async guest focus() after click: must still suppress focus-visible.
    assert!(rt.focus(root, 1).unwrap());
    let q_click = quads(&rt.draw(area).unwrap());
    assert!(
        q_click.iter().any(|q| q.border_color == Some(foc_border)),
        "clicked button still receives focused border"
    );
    assert!(
        !has_ring(&q_click),
        "clicked button must not draw :focus-visible ring: {q_click:?}"
    );

    // Tab moves focus to button 2 and turns `:focus-visible` ring on.
    let _ = rt
        .act_on_key(&KeyEvent {
            key: "Tab".to_owned(),
            code: "Tab".to_owned(),
            text: None,
            down: true,
            repeat: false,
            modifiers: Modifiers::default(),
        })
        .unwrap();
    let q_tab = quads(&rt.draw(area).unwrap());
    assert!(
        has_ring(&q_tab),
        "Tab-focused button must draw :focus-visible ring: {q_tab:?}"
    );

    // Clicking back on button 1 clears `:focus-visible` ring cleanly.
    let _ = rt
        .pointer(PointerInput::Button {
            x: 20.0,
            y: 16.0,
            button: 0,
            down: true,
        })
        .unwrap();
    let q_reclick = quads(&rt.draw(area).unwrap());
    assert!(
        !has_ring(&q_reclick),
        "pointer reclick must clear :focus-visible ring: {q_reclick:?}"
    );
}
