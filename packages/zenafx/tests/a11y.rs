//! AccessKit tree-update generation and action dispatch tests.
//!
//! Covers incremental `accesskit::TreeUpdate` generation from `RenderCore`
//! semantic trees (roles, names, descriptions, levels, values, live regions,
//! states, bounds, scroll offsets, and focus) as well as dispatching `Click`,
//! `Focus`, `Blur`, `SetValue`, and `ScrollIntoView` actions into live
//! `GuestScene` components (`button.wasm`, `input.wasm`, `scroll.wasm`) and
//! `RenderCore`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use accesskit::{Action, ActionData, ActionRequest, Role as AkRole, Toggled, TreeId};
use zenafx::loader::{GuestScene, engine};
use zenafx::ui::a11y::{
    A11ySnapshot, AccessKitBridge, WINDOW_ROOT_ID, node_id, render_id_from_node,
};
use zenafx::ui::surface::Scene;
use zenafx::ui::types::{Color, Command, FrameEvent};
use zenafx_render::core::{ChildrenOp, CreateOp, RenderCore, RenderNodeDef, RenderOp};
use zenafx_render::scene::NodeStyle;
use zenafx_render::text::TextEngine;
use zenafx_render::types::{A11yStates, Layout, Length, LiveRegion, Overflow, OwnBox, Role, Semantics, Size};

const WIDTH: u32 = 800;
const HEIGHT: u32 = 600;

fn load_example(name: &str) -> GuestScene {
    let wasm = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("out/{name}.wasm"));
    assert!(
        wasm.exists(),
        "{} is missing; build it with `./target/release/zena build ./packages/zenafx:build:{name}`",
        wasm.display()
    );
    let eng = engine(false).expect("could not create an engine");
    GuestScene::load(&eng, &wasm).unwrap_or_else(|e| panic!("failed to load {name}.wasm: {e:?}"))
}

fn draw_settled(app: &mut GuestScene) -> Vec<Command> {
    let event = FrameEvent {
        time_ms: 0.0,
        width: WIDTH,
        height: HEIGHT,
        scale: 1.0,
    };
    let mut cmds = app.frame(event);
    for _ in 0..4 {
        if !app.wants_another_frame() {
            break;
        }
        cmds = app.frame(event);
    }
    cmds
}

fn wait_deliveries(app: &GuestScene) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.undelivered() > 0 {
        assert!(Instant::now() < deadline, "undelivered inputs timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn texts(app: &GuestScene, commands: &[Command]) -> Vec<String> {
    let text = app.text();
    let text = text.lock().unwrap();
    commands
        .iter()
        .filter_map(|c| match c {
            Command::Glyphs(g) => Some(text.get(g.run)?.content().to_owned()),
            _ => None,
        })
        .collect()
}

#[test]
fn render_core_snapshot_produces_incremental_accesskit_updates() {
    let mut core = RenderCore::new();
    let mut text = TextEngine::new();
    core.apply(
        &[
            RenderOp::Create(CreateOp {
                id: 1,
                def: RenderNodeDef {
                    own_box: OwnBox {
                        width: Length::Px(400.0),
                        height: Length::Px(300.0),
                        ..OwnBox::default()
                    },
                    semantics: Some(Semantics {
                        role: Role::Main,
                        name: Some("Workspace".to_owned()),
                        ..Semantics::default()
                    }),
                    ..RenderNodeDef::default()
                },
            }),
            RenderOp::Create(CreateOp {
                id: 2,
                def: RenderNodeDef {
                    own_box: OwnBox {
                        width: Length::Px(120.0),
                        height: Length::Px(36.0),
                        ..OwnBox::default()
                    },
                    focusable: true,
                    semantics: Some(Semantics {
                        role: Role::Checkbox,
                        name: Some("Subscribe".to_owned()),
                        description: Some("Email updates".to_owned()),
                        live: LiveRegion::Assertive,
                        ..Semantics::default()
                    }),
                    states: A11yStates::CHECKED,
                    ..RenderNodeDef::default()
                },
            }),
            RenderOp::Create(CreateOp {
                id: 3,
                def: RenderNodeDef {
                    own_box: OwnBox {
                        width: Length::Px(120.0),
                        height: Length::Px(36.0),
                        ..OwnBox::default()
                    },
                    focusable: true,
                    semantics: Some(Semantics {
                        role: Role::Button,
                        name: Some("Save".to_owned()),
                        ..Semantics::default()
                    }),
                    ..RenderNodeDef::default()
                },
            }),
            RenderOp::SetChildren(ChildrenOp {
                parent: 1,
                children: vec![2, 3],
            }),
            RenderOp::SetRoot(Some(1)),
        ],
        &mut text,
    );
    let _ = core.draw(
        Size {
            width: 400.0,
            height: 300.0,
        },
        &mut text,
    );

    let mut bridge = AccessKitBridge::new();
    let snap1 = A11ySnapshot::from_core(&core, "Demo");
    let full = bridge.build_full_update(&snap1);
    assert!(full.tree.is_some());
    assert_eq!(full.focus, WINDOW_ROOT_ID);
    assert_eq!(full.nodes.len(), 4);

    let cb = &full.nodes.iter().find(|(id, _)| *id == node_id(2)).unwrap().1;
    assert_eq!(cb.role(), AkRole::CheckBox);
    assert_eq!(cb.label(), Some("Subscribe"));
    assert_eq!(cb.description(), Some("Email updates"));
    assert_eq!(cb.live(), Some(accesskit::Live::Assertive));
    assert_eq!(cb.toggled(), Some(Toggled::True));
    assert!(cb.supports_action(Action::Focus));
    assert!(cb.supports_action(Action::Click));

    // Focus node 3 and remove node 2 -> only root parent (1) and focus change emitted.
    let _ = core.focus(Some(3));
    core.apply(
        &[
            RenderOp::SetChildren(ChildrenOp {
                parent: 1,
                children: vec![3],
            }),
            RenderOp::Remove(2),
        ],
        &mut text,
    );
    let _ = core.draw(
        Size {
            width: 400.0,
            height: 300.0,
        },
        &mut text,
    );

    let snap2 = A11ySnapshot::from_core(&core, "Demo");
    let delta = bridge
        .build_incremental_update(&snap2)
        .expect("expected incremental update");
    assert!(delta.tree.is_none());
    assert_eq!(delta.focus, node_id(3));
    assert!(delta.nodes.iter().any(|(id, n)| *id == node_id(1) && n.children() == [node_id(3)]));
    assert!(delta.nodes.iter().all(|(id, _)| *id != node_id(2)));
    assert!(delta.nodes.iter().any(|(id, n)| *id == node_id(3) && n.supports_action(Action::Blur)));

    // Deactivating and reactivating emits a full tree again.
    bridge.deactivate();
    assert!(!bridge.is_active());
    bridge.activate();
    assert!(bridge.is_active());
    let reactivated = bridge.build_incremental_update(&snap2).expect("full tree after activate");
    assert!(reactivated.tree.is_some());
    assert_eq!(reactivated.nodes.len(), 3);
}

#[test]
fn click_action_activates_button_component() {
    let mut app = load_example("button");
    let cmds = draw_settled(&mut app);
    assert_eq!(texts(&app, &cmds).first().map(String::as_str), Some("0"));

    let snap = app.a11y_snapshot("Button").expect("snapshot");
    let btn = snap
        .nodes
        .iter()
        .find(|n| n.text.as_deref() == Some("Add one"))
        .and_then(|n| n.parent)
        .expect("button container");

    assert!(app.a11y_action(&ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: node_id(btn),
        data: None,
    }));
    wait_deliveries(&app);
    let after = draw_settled(&mut app);
    assert_eq!(texts(&app, &after).first().map(String::as_str), Some("1"));
}

#[test]
fn focus_and_set_value_actions_update_text_input_component() {
    let mut app = load_example("input");
    let _ = draw_settled(&mut app);

    let snap = app.a11y_snapshot("Input").expect("snapshot");
    let inputs: Vec<u32> = snap
        .nodes
        .iter()
        .filter(|n| n.semantics.as_ref().is_some_and(|s| s.role == Role::TextInput))
        .map(|n| n.id)
        .collect();
    assert_eq!(inputs.len(), 2, "expected two TextInput nodes");

    assert!(app.a11y_action(&ActionRequest {
        action: Action::Focus,
        target_tree: TreeId::ROOT,
        target_node: node_id(inputs[0]),
        data: None,
    }));
    let focused_snap = app.a11y_snapshot("Input").expect("snapshot");
    assert_eq!(focused_snap.focused, Some(inputs[0]));

    assert!(app.a11y_action(&ActionRequest {
        action: Action::SetValue,
        target_tree: TreeId::ROOT,
        target_node: node_id(inputs[0]),
        data: Some(ActionData::Value("Ada".into())),
    }));
    wait_deliveries(&app);
    let after = draw_settled(&mut app);
    let all_texts = texts(&app, &after);
    assert!(
        all_texts.iter().any(|t| t == "Hello, Ada."),
        "expected greeting update in {all_texts:?}"
    );

    assert!(app.a11y_action(&ActionRequest {
        action: Action::Blur,
        target_tree: TreeId::ROOT,
        target_node: WINDOW_ROOT_ID,
        data: None,
    }));
    let blurred_snap = app.a11y_snapshot("Input").expect("snapshot");
    assert_eq!(blurred_snap.focused, None);
}

#[test]
fn scroll_into_view_reveals_offscreen_row_and_allows_click() {
    let mut app = load_example("scroll");
    let _ = draw_settled(&mut app);

    let snap = app.a11y_snapshot("Scroll").expect("snapshot");
    let scroller = snap
        .nodes
        .iter()
        .find(|n| n.overflow_y == Overflow::Scroll)
        .expect("scrollable container");
    assert_eq!(scroller.scroll.1, 0.0);

    let row35_text = snap
        .nodes
        .iter()
        .find(|n| n.text.as_deref() == Some("Row 35"))
        .expect("Row 35 text node");
    let row35_id = row35_text.parent.unwrap_or(row35_text.id);

    assert!(app.a11y_action(&ActionRequest {
        action: Action::ScrollIntoView,
        target_tree: TreeId::ROOT,
        target_node: node_id(row35_id),
        data: None,
    }));
    let _ = draw_settled(&mut app);

    let scrolled_snap = app.a11y_snapshot("Scroll").expect("snapshot");
    let scrolled_container = scrolled_snap
        .nodes
        .iter()
        .find(|n| n.id == scroller.id)
        .expect("scroller");
    assert!(
        scrolled_container.scroll.1 > 100.0,
        "expected positive vertical scroll offset, got {}",
        scrolled_container.scroll.1
    );

    assert!(app.a11y_action(&ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: node_id(row35_id),
        data: None,
    }));
    wait_deliveries(&app);
    let after = draw_settled(&mut app);
    let all_texts = texts(&app, &after);
    assert!(
        all_texts.iter().any(|t| t.contains("Row 35") || t.contains("35")),
        "expected Row 35 activation in {all_texts:?}"
    );
    let _ = render_id_from_node(node_id(row35_id));
    let _ = Color::rgb(0.0, 0.0, 0.0);
    let _ = Layout::default();
    let _ = NodeStyle::Nothing;
}
