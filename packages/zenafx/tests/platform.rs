//! End-to-end Wasmtime integration tests for the Zena platform component
//! (`zenafx:platform@0.1.0`) running over the minimal Rust native core
//! (`zenafx:core/render@0.1.0`).

use std::path::PathBuf;

use zenafx::loader::style::{
    BuiltinProperty, Condition, Declaration, HostAttribute, Reach, Rule, StyleKey, StyleValue,
    StylesheetDef,
};
use zenafx::loader::{BindingUpdate, PlatformRuntime, TemplateDef, TemplateRef, engine};
use zenafx_render::events::{Modifiers, Phase, PointerInput, PointerKind, Scope};
use zenafx_render::scene::{
    Binding, BindingTarget, BindingValue, Cursor, NodeDef, NodeStyle, TextContent,
};
use zenafx_render::types::{
    A11yStates, Align, Axis, BoxStyle, CaretStyle, Color, Command, DecorationLayer,
    DecorationUnderline, Edges, FillRule, Flex, ImageContent, ImageFit, Justify, Layout, Length,
    LiveRegion, OverlayDismissReason, OverlayTier, OwnBox, PathData, Placement, Quad,
    RangeDecoration, Rect, Role, Semantics, Size, TextCaret, TextRange, TextSpan, TextStyle,
    VectorGraphic, VectorLayer, VectorPaint,
};
use zenafx::loader::platform::{PlatformOverlayAnchor, PlatformOverlaySpec};

fn platform() -> PlatformRuntime {
    let wasm = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("out/platform.wasm");
    assert!(
        wasm.exists(),
        "{} is missing; build it with `zena build packages/zenafx-platform/src/main.zena -o packages/zenafx/out/platform.wasm --target component --wit packages/zenafx/wit/deps/platform/platform.wit --world platform`",
        wasm.display()
    );
    let eng = engine(false).expect("could not create wasmtime engine");
    PlatformRuntime::load(&eng, &wasm).expect("could not load platform component")
}

fn box_node(width: Length, height: Length, bg: Color) -> NodeDef {
    NodeDef {
        own_box: OwnBox {
            width,
            height,
            ..OwnBox::default()
        },
        layout: Layout::Flex(Flex::default()),
        style: NodeStyle::Fill(BoxStyle {
            background: Some(bg),
            opacity: 1.0,
            ..BoxStyle::default()
        }),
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

fn slot_node() -> NodeDef {
    NodeDef {
        own_box: OwnBox::default(),
        layout: Layout::Flex(Flex::default()),
        style: NodeStyle::Nothing,
        first_child: 0,
        child_count: 0,
        is_slot: true,
        cursor: None,
        focusable: false,
        editable: false,
        unselectable: false,
        semantics: None,
    }
}

fn text_node(s: &str) -> NodeDef {
    NodeDef {
        own_box: OwnBox::default(),
        layout: Layout::Flex(Flex::default()),
        style: NodeStyle::Text(TextContent {
            content: s.to_owned(),
            style: TextStyle::default(),
        }),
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

fn quads(cmds: &[Command]) -> Vec<Quad> {
    cmds.iter()
        .filter_map(|c| match c {
            Command::Quad(q) => Some(*q),
            _ => None,
        })
        .collect()
}

#[test]
fn templates_slots_and_hole_patching_flatten_into_render_core() {
    let mut rt = platform();
    let root = rt.root().unwrap();

    let red = Color::rgb(1.0, 0.0, 0.0);
    let green = Color::rgb(0.0, 1.0, 0.0);
    let blue = Color::rgb(0.0, 0.0, 1.0);

    // Card template: node 0 is row container, node 1 is a slot.
    let mut card = box_node(Length::Px(300.0), Length::Px(100.0), red);
    card.own_box.padding = Edges::all(10.0);
    card.layout = Layout::Flex(Flex {
        axis: Axis::Row,
        justify_content: Justify::Start,
        align_items: Align::Start,
        gap: 10.0,
        ..Flex::default()
    });
    card.first_child = 1;
    card.child_count = 1;
    card.cursor = Some(Cursor::Pointer);

    rt.render(
        root,
        TemplateRef::Fresh(TemplateDef {
            id: 1,
            nodes: vec![card, slot_node()],
            bindings: vec![Binding {
                node: 0,
                target: BindingTarget::Style,
            }],
        }),
        vec![],
    )
    .unwrap();

    // RenderCore never sees the slot node — only the root box (1 node).
    assert_eq!(rt.core().lock().unwrap().len(), 1);

    // Add two children into slot 0.
    let kids = rt.content(root, 0, 2).unwrap().expect("slot 0 exists");
    assert_eq!(kids.len(), 2);

    rt.render(
        kids[0],
        TemplateRef::Fresh(TemplateDef {
            id: 2,
            nodes: vec![box_node(Length::Px(50.0), Length::Px(40.0), green)],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();
    rt.render(
        kids[1],
        TemplateRef::Fresh(TemplateDef {
            id: 3,
            nodes: vec![box_node(Length::Px(60.0), Length::Px(40.0), blue)],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();

    // 3 concrete render nodes (root + 2 children; slot is flattened away).
    assert_eq!(rt.core().lock().unwrap().len(), 3);

    let vp = Size {
        width: 400.0,
        height: 300.0,
    };
    let cmds = rt.draw(vp).unwrap();
    let qs = quads(&cmds);
    assert_eq!(qs.len(), 3);
    assert_eq!(
        qs[1].bounds,
        Rect {
            x: 10.0,
            y: 10.0,
            width: 50.0,
            height: 40.0
        }
    );
    assert_eq!(
        qs[2].bounds,
        Rect {
            x: 70.0,
            y: 10.0,
            width: 60.0,
            height: 40.0
        }
    );

    // Inherited cursor from parent card propagates to child in RenderCore.
    let _ = rt.pointer(PointerInput::Moved { x: 20.0, y: 20.0 }).unwrap();
    assert_eq!(rt.core().lock().unwrap().cursor(), Cursor::Pointer);

    // Patching hole 0 on root updates background and keeps slot children intact.
    let yellow = Color::rgb(1.0, 1.0, 0.0);
    rt.render(
        root,
        TemplateRef::Known(1),
        vec![BindingUpdate {
            binding: 0,
            value: BindingValue::Style(BoxStyle {
                background: Some(yellow),
                opacity: 1.0,
                ..BoxStyle::default()
            }),
        }],
    )
    .unwrap();
    let qs2 = quads(&rt.draw(vp).unwrap());
    assert_eq!(qs2.len(), 3);
    assert_eq!(qs2[0].background, Some(yellow));
    assert_eq!(qs2[1].background, Some(green));
    assert_eq!(qs2[2].background, Some(blue));
}

#[test]
fn detached_nodes_and_set_slot_reorder_and_drop_cleanly() {
    let mut rt = platform();
    let root = rt.root().unwrap();

    let mut container = box_node(Length::Px(300.0), Length::Px(100.0), Color::rgb(1.0, 1.0, 1.0));
    container.layout = Layout::Flex(Flex {
        axis: Axis::Row,
        justify_content: Justify::Start,
        align_items: Align::Start,
        gap: 0.0,
        ..Flex::default()
    });
    container.first_child = 1;
    container.child_count = 1;

    rt.render(
        root,
        TemplateRef::Fresh(TemplateDef {
            id: 1,
            nodes: vec![container, slot_node()],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();

    let a = rt.create_node().unwrap();
    let b = rt.create_node().unwrap();
    let red = Color::rgb(1.0, 0.0, 0.0);
    let blue = Color::rgb(0.0, 0.0, 1.0);

    rt.render(
        a,
        TemplateRef::Fresh(TemplateDef {
            id: 2,
            nodes: vec![box_node(Length::Px(50.0), Length::Px(30.0), red)],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();
    rt.render(
        b,
        TemplateRef::Fresh(TemplateDef {
            id: 3,
            nodes: vec![box_node(Length::Px(80.0), Length::Px(30.0), blue)],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();

    assert!(rt.set_slot(root, 0, vec![a, b]).unwrap());
    let vp = Size {
        width: 300.0,
        height: 200.0,
    };
    let qs = quads(&rt.draw(vp).unwrap());
    assert_eq!(qs[1].bounds.x, 0.0);
    assert_eq!(qs[1].background, Some(red));
    assert_eq!(qs[2].bounds.x, 50.0);
    assert_eq!(qs[2].background, Some(blue));

    // Reorder [b, a]: b moves to x=0, a moves to x=80.
    assert!(rt.set_slot(root, 0, vec![b, a]).unwrap());
    let qs = quads(&rt.draw(vp).unwrap());
    assert_eq!(qs[1].bounds.x, 0.0);
    assert_eq!(qs[1].background, Some(blue));
    assert_eq!(qs[2].bounds.x, 80.0);
    assert_eq!(qs[2].background, Some(red));

    // Detach `a` via set_slot([b]): `a` stays alive in RenderCore until dropped.
    assert!(rt.set_slot(root, 0, vec![b]).unwrap());
    assert_eq!(quads(&rt.draw(vp).unwrap()).len(), 2);
    assert_eq!(rt.core().lock().unwrap().len(), 3);

    // Dropping `a`'s handle frees its render node.
    assert!(rt.drop_node(a).unwrap());
    assert_eq!(rt.core().lock().unwrap().len(), 2);
}

#[test]
fn hover_and_press_restyle_and_logical_event_routing_across_slots() {
    let mut rt = platform();
    let root = rt.root().unwrap();

    let idle = Color::rgb(0.2, 0.2, 0.2);
    let hover = Color::rgb(0.4, 0.4, 0.9);
    let pressed = Color::rgb(0.9, 0.2, 0.2);

    // Button (node 0) contains a slot (node 1); stylesheet restyles node 0 when hovered/pressed.
    let mut btn = box_node(Length::Px(120.0), Length::Px(40.0), idle);
    btn.first_child = 1;
    btn.child_count = 1;

    rt.render(
        root,
        TemplateRef::Fresh(TemplateDef {
            id: 1,
            nodes: vec![btn, slot_node()],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();

    rt.define_stylesheet(StylesheetDef {
        id: 1,
        conditions: vec![
            Condition::Flag(StyleKey::Host(HostAttribute::Hovered)),
            Condition::Flag(StyleKey::Host(HostAttribute::Pressed)),
        ],
        rules: vec![
            Rule {
                when: Some(0),
                then: vec![Declaration {
                    property: StyleKey::Builtin(BuiltinProperty::Background),
                    value: StyleValue::Color(hover),
                    is_default: false,
                }],
            },
            Rule {
                when: Some(1),
                then: vec![Declaration {
                    property: StyleKey::Builtin(BuiltinProperty::Background),
                    value: StyleValue::Color(pressed),
                    is_default: false,
                }],
            },
        ],
    })
    .unwrap();
    assert!(rt.attach_stylesheet(root, 0, 1, Reach::Node).unwrap());

    let kids = rt.content(root, 0, 1).unwrap().unwrap();
    rt.render(
        kids[0],
        TemplateRef::Fresh(TemplateDef {
            id: 2,
            nodes: vec![text_node("Click me")],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();

    // Register enter/leave/down listeners on slot 1 (subtree) and root 0 (bubble).
    assert!(
        rt.listen_pointer(root, 1, 10, PointerKind::Enter, Scope::Subtree, Phase::Bubble)
            .unwrap()
    );
    assert!(
        rt.listen_pointer(root, 1, 11, PointerKind::Down, Scope::Subtree, Phase::Intercept)
            .unwrap()
    );
    assert!(
        rt.listen_pointer(root, 0, 12, PointerKind::Down, Scope::Subtree, Phase::Bubble)
            .unwrap()
    );

    let vp = Size {
        width: 300.0,
        height: 200.0,
    };
    assert_eq!(quads(&rt.draw(vp).unwrap())[0].background, Some(idle));

    // Move pointer over button -> hover restyle triggers + Enter listener on slot fires.
    let (deliveries, restyled) = rt.pointer(PointerInput::Moved { x: 20.0, y: 15.0 }).unwrap();
    assert!(restyled);
    assert_eq!(quads(&rt.draw(vp).unwrap())[0].background, Some(hover));
    assert_eq!(deliveries.len(), 1);
    assert_eq!(deliveries[0].calls[0].listener, 10);
    assert_eq!(deliveries[0].calls[0].event.kind, PointerKind::Enter);

    // Press button -> pressed restyle overrides hover + Intercept (slot 11) fires before Bubble (root 12).
    let (deliveries, restyled) = rt
        .pointer(PointerInput::Button {
            x: 20.0,
            y: 15.0,
            button: 0,
            down: true,
        })
        .unwrap();
    assert!(restyled);
    assert_eq!(quads(&rt.draw(vp).unwrap())[0].background, Some(pressed));
    assert_eq!(deliveries.len(), 1);
    let ids: Vec<u32> = deliveries[0].calls.iter().map(|c| c.listener).collect();
    assert_eq!(ids, vec![11, 12]);

    // Replacing root's template ends its old listeners.
    rt.render(
        root,
        TemplateRef::Fresh(TemplateDef {
            id: 99,
            nodes: vec![box_node(Length::Px(50.0), Length::Px(50.0), idle)],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();
    let mut ended = rt.take_ended_listeners().unwrap();
    ended.sort();
    assert_eq!(ended, vec![10, 11, 12]);
}

#[test]
fn focus_blur_semantics_modifiers_and_pointer_cancel() {
    let mut rt = platform();
    let root = rt.root().unwrap();

    let mut container = box_node(Length::Px(300.0), Length::Px(200.0), Color::rgb(1.0, 1.0, 1.0));
    container.first_child = 1;
    container.child_count = 1;
    container.focusable = true;
    container.semantics = Some(Semantics {
        role: Role::Button,
        name: Some("Action".to_owned()),
        description: Some("Runs an action".to_owned()),
        level: None,
        live: LiveRegion::Polite,
        value_now: None,
        value_min: None,
        value_max: None,
        value_text: None,
    });

    rt.render(
        root,
        TemplateRef::Fresh(TemplateDef {
            id: 1,
            nodes: vec![container, text_node("Press")],
            bindings: vec![Binding {
                node: 0,
                target: BindingTarget::Semantics,
            }],
        }),
        vec![],
    )
    .unwrap();

    assert!(
        rt.listen_pointer(root, 0, 20, PointerKind::Down, Scope::Subtree, Phase::Bubble)
            .unwrap()
    );
    assert!(
        rt.listen_pointer(root, 0, 21, PointerKind::Cancel, Scope::Subtree, Phase::Bubble)
            .unwrap()
    );
    assert!(rt.set_state(root, 0, HostAttribute::Checked, true).unwrap());
    assert!(rt.set_state(root, 0, HostAttribute::Disabled, true).unwrap());

    let vp = Size {
        width: 300.0,
        height: 200.0,
    };
    let _ = rt.draw(vp).unwrap();

    // Check semantics & states on the render node inside RenderCore.
    {
        let core = rt.core().lock().unwrap();
        let tree = core.inspect_tree();
        let root_info = tree.first().expect("root node");
        let sem = root_info.semantics.as_ref().expect("semantics attached");
        assert_eq!(sem.role, Role::Button);
        assert_eq!(sem.name.as_deref(), Some("Action"));
        assert_eq!(sem.live, LiveRegion::Polite);
        assert!(root_info.states.contains(A11yStates::CHECKED));
        assert!(root_info.states.contains(A11yStates::DISABLED));
    }

    // Programmatic focus & blur through platform.wasm -> RenderCore.
    assert!(rt.focus(root, 0).unwrap());
    assert!(rt.core().lock().unwrap().focused().is_some());
    rt.blur().unwrap();
    assert_eq!(rt.core().lock().unwrap().focused(), None);

    // Modifiers & click_count propagation + PointerInput::Cancel delivery.
    {
        let mut core = rt.core().lock().unwrap();
        core.set_modifiers(Modifiers {
            shift: true,
            control: false,
            alt: true,
            meta: false,
        });
    }
    let (deliveries, _) = rt
        .pointer(PointerInput::Button {
            x: 10.0,
            y: 10.0,
            button: 0,
            down: true,
        })
        .unwrap();
    assert_eq!(deliveries.len(), 1);
    let ev = &deliveries[0].calls[0].event;
    assert_eq!(ev.kind, PointerKind::Down);
    assert_eq!(ev.click_count, 1);
    assert!(ev.modifiers.shift && ev.modifiers.alt && !ev.modifiers.control);

    let (cancel_deliveries, _) = rt.pointer(PointerInput::Cancel).unwrap();
    assert_eq!(cancel_deliveries.len(), 1);
    assert_eq!(cancel_deliveries[0].calls[0].event.kind, PointerKind::Cancel);
}

#[test]
fn vector_image_overlay_and_text_extensions_through_platform() {
    let mut rt = platform();
    let root = rt.root().unwrap();
    let vp = Size {
        width: 400.0,
        height: 300.0,
    };

    // Minimal valid 1x1 RGBA PNG.
    let png: Vec<u8> = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8,
        0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let img_id = rt.create_image(png).unwrap().expect("1x1 png");
    assert_eq!(
        rt.image_size(img_id).unwrap(),
        Some(Size {
            width: 1.0,
            height: 1.0
        })
    );

    let vec_style = NodeStyle::Vector(VectorGraphic {
        view_box: Rect {
            x: 0.0,
            y: 0.0,
            width: 24.0,
            height: 24.0,
        },
        layers: vec![VectorLayer {
            path: PathData::Svg("M 0 0 L 24 0 L 24 24 Z".to_owned()),
            fill: Some(VectorPaint::CurrentColor(1.0)),
            stroke: None,
            fill_rule: FillRule::NonZero,
        }],
        color: Color::rgb(0.2, 0.4, 0.8),
        opacity: 1.0,
    });
    let img_style = NodeStyle::Image(ImageContent {
        image: img_id,
        fit: ImageFit::Contain,
        opacity: 1.0,
        corner_radius: 4.0,
        corner_radii: None,
    });

    rt.render(
        root,
        TemplateRef::Fresh(TemplateDef {
            id: 10,
            nodes: vec![
                NodeDef {
                    own_box: OwnBox {
                        width: Length::Px(400.0),
                        height: Length::Px(300.0),
                        ..OwnBox::default()
                    },
                    layout: Layout::Flex(Flex {
                        axis: Axis::Column,
                        justify_content: Justify::Start,
                        align_items: Align::Start,
                        gap: 8.0,
                        ..Flex::default()
                    }),
                    style: NodeStyle::Nothing,
                    first_child: 1,
                    child_count: 3,
                    is_slot: false,
                    cursor: None,
                    focusable: false,
                    editable: false,
                    unselectable: false,
                    semantics: None,
                },
                NodeDef {
                    own_box: OwnBox::default(),
                    layout: Layout::Flex(Flex::default()),
                    style: vec_style,
                    first_child: 0,
                    child_count: 0,
                    is_slot: false,
                    cursor: None,
                    focusable: false,
                    editable: false,
                    unselectable: false,
                    semantics: None,
                },
                NodeDef {
                    own_box: OwnBox::default(),
                    layout: Layout::Flex(Flex::default()),
                    style: img_style,
                    first_child: 0,
                    child_count: 0,
                    is_slot: false,
                    cursor: None,
                    focusable: false,
                    editable: false,
                    unselectable: false,
                    semantics: None,
                },
                text_node("hello world"),
            ],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();

    assert!(rt.set_text_spans(
        root,
        3,
        vec![TextSpan {
            start: 6,
            end: 11,
            color: Some(Color::rgb(0.9, 0.2, 0.2)),
            weight: Some(700),
            italic: None,
            font_family: None,
            underline: Some(true),
            strikethrough: None,
        }],
    ).unwrap());
    assert!(rt.set_text_decorations(
        root,
        3,
        vec![RangeDecoration {
            start: 0,
            end: 5,
            background: Some(Color::rgba(0.1, 0.5, 0.9, 0.2)),
            border_color: None,
            border_width: 0.0,
            corner_radius: 2.0,
            underline_style: DecorationUnderline::Wavy,
            underline_color: Some(Color::rgb(0.9, 0.1, 0.1)),
            layer: DecorationLayer::BehindText,
        }],
    ).unwrap());
    assert!(rt.set_text_carets(
        root,
        3,
        vec![TextCaret {
            offset: 2,
            style: CaretStyle::Underline,
            color: Color::rgb(0.0, 0.7, 0.3),
        }],
    ).unwrap());

    let ov = rt.create_node().unwrap();
    rt.render(
        ov,
        TemplateRef::Fresh(TemplateDef {
            id: 11,
            nodes: vec![NodeDef {
                own_box: OwnBox {
                    width: Length::Px(100.0),
                    height: Length::Px(40.0),
                    ..OwnBox::default()
                },
                layout: Layout::Flex(Flex::default()),
                style: NodeStyle::Fill(BoxStyle {
                    background: Some(Color::rgb(0.2, 0.2, 0.2)),
                    opacity: 1.0,
                    ..BoxStyle::default()
                }),
                first_child: 0,
                child_count: 0,
                is_slot: false,
                cursor: None,
                focusable: false,
                editable: false,
                unselectable: false,
                semantics: None,
            }],
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();
    assert!(rt.show_overlay(
        ov,
        PlatformOverlaySpec {
            tier: OverlayTier::Popover,
            anchor: Some(PlatformOverlayAnchor {
                node: root,
                target: 1,
                placement: Placement::BottomStart,
                main_offset: 4.0,
                cross_offset: 0.0,
                flip: true,
                shift: true,
            }),
            modal: true,
            scrim_color: Some(Color::rgba(0.0, 0.0, 0.0, 0.4)),
            dismiss_on_outside: true,
            dismiss_on_escape: true,
        },
    ).unwrap());

    let cmds = rt.draw(vp).unwrap();
    let vec_cmd = cmds.iter().find_map(|c| match c {
        Command::Vector(v) => Some(v),
        _ => None,
    }).expect("expected Command::Vector");
    assert_eq!(vec_cmd.layers.len(), 1);
    assert_eq!(vec_cmd.layers[0].fill, Some(VectorPaint::CurrentColor(1.0)));
    assert!(cmds.iter().any(|c| matches!(c, Command::Image(_))));
    assert!(cmds.iter().any(|c| matches!(c, Command::Decoration(_))));
    assert_eq!(rt.text_word_bounds(root, 3, 1).unwrap(), TextRange { start: 0, end: 5 });
    assert!(!rt.text_range_rects(root, 3, 0, 5).unwrap().is_empty());

    // Outside click + Escape dismissals surface through take_overlay_dismissals
    let _ = rt.pointer(PointerInput::Button {
        x: 350.0,
        y: 250.0,
        button: 0,
        down: true,
    }).unwrap();
    let d1 = rt.take_overlay_dismissals().unwrap();
    assert_eq!(d1.len(), 1);
    assert_eq!(d1[0].reason, OverlayDismissReason::OutsideClick);

    let _ = rt.route_key(&zenafx_render::events::KeyEvent {
        key: "Escape".to_owned(),
        code: "Escape".to_owned(),
        text: None,
        down: true,
        repeat: false,
        modifiers: Modifiers::default(),
    }).unwrap();
    let d2 = rt.take_overlay_dismissals().unwrap();
    assert_eq!(d2.len(), 1);
    assert_eq!(d2[0].reason, OverlayDismissReason::Escape);

    assert!(rt.hide_overlay(ov).unwrap());
    rt.drop_image(img_id).unwrap();
    assert_eq!(rt.image_size(img_id).unwrap(), None);
}

#[test]
fn scroll_property_watcher_skips_subtree_style_resolution() {
    use zenafx::loader::style::WatcherUpdate;
    use zenafx_render::types::Overflow;

    let mut rt = platform();
    let root = rt.root().unwrap();
    let mut nodes = vec![NodeDef {
        own_box: OwnBox {
            width: Length::Px(200.0),
            height: Length::Px(100.0),
            overflow_y: Overflow::Scroll,
            ..OwnBox::default()
        },
        layout: Layout::Flex(Flex {
            axis: Axis::Column,
            ..Flex::default()
        }),
        style: NodeStyle::Fill(BoxStyle {
            background: Some(Color::rgb(1.0, 1.0, 1.0)),
            opacity: 1.0,
            ..BoxStyle::default()
        }),
        first_child: 1,
        child_count: 10,
        is_slot: false,
        cursor: None,
        focusable: false,
        editable: false,
        unselectable: false,
        semantics: None,
    }];
    for _ in 0..10 {
        nodes.push(NodeDef {
            own_box: OwnBox {
                width: Length::Px(180.0),
                height: Length::Px(40.0),
                shrink: 0.0,
                ..OwnBox::default()
            },
            layout: Layout::Flex(Flex::default()),
            style: NodeStyle::Fill(BoxStyle {
                background: Some(Color::rgb(0.9, 0.9, 0.9)),
                opacity: 1.0,
                ..BoxStyle::default()
            }),
            first_child: 0,
            child_count: 0,
            is_slot: false,
            cursor: None,
            focusable: false,
            editable: false,
            unselectable: false,
            semantics: None,
        });
    }
    rt.render(
        root,
        TemplateRef::Fresh(TemplateDef {
            id: 42,
            nodes,
            bindings: vec![],
        }),
        vec![],
    )
    .unwrap();

    // Register a property watcher on ScrollY (the exact pattern used by TextArea / ScrollView).
    let _ = rt
        .watch_property(root, 0, 77, StyleKey::Host(HostAttribute::ScrollY))
        .unwrap();
    let _ = rt.draw(Size {
        width: 200.0,
        height: 100.0,
    });
    let _ = rt.take_watcher_updates().unwrap();
    let _ = rt.take_platform_stats();

    // Wheel-scroll the container; watcher must receive the new ScrollY,
    // while zero logical nodes undergo style cascade resolution!
    let (_, needs_redraw) = rt
        .pointer(PointerInput::Wheel {
            x: 50.0,
            y: 50.0,
            dx: 0.0,
            dy: 40.0,
        })
        .unwrap();
    assert!(needs_redraw);
    let stats = rt.take_platform_stats();
    assert_eq!(
        stats.style_nodes_visited, 0,
        "pure ScrollY property watcher must not trigger resolveNodeAndSubtree"
    );
    let updates = rt.take_watcher_updates().unwrap();
    assert!(
        updates.iter().any(|u| matches!(
            u,
            WatcherUpdate::Property(p)
                if p.watcher == 77 && matches!(p.value, Some(StyleValue::Number(y)) if (y - 40.0).abs() < 0.5)
        )),
        "expected ScrollY watcher update with value 40.0, got {updates:?}"
    );
}
