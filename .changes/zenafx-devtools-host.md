## zenafx

### Added

- Add `zenafx:host/devtools@0.1.0` WIT interface and host implementation (`DevToolsHost`, `SceneDevToolsController`, `devtools_test` support) exposing tree/node inspection, matched stylesheet rules and resolved property origins, active flags, accessibility relations, frame timings, element picker controls, dock modes (`right`, `bottom`, `window`), and full or node-cropped PNG `capture-screenshot`.
- Wire `Ctrl/Cmd+Shift+C` element picker, `Alt` measurement mode, `F12` toggle, `--devtools`, and `--devtools-dock` in `zfx` and `surface.rs`.
- Upgrade `RenderCore` inspect overlay with margin/padding/content box-model bands, persistent selected node outlines, node badges, pixel measurement guides (`compute_measurement_guides`), and `Painter::to_png` node sub-rect cropping.
- Export `inspect-styles` and `logical-id-for-render` on `zenafx:platform/runtime` reporting logical hierarchy, matched rules, resolved properties with override origins, and active attributes.
- Expose `engine_inspect_tree_json`, `core_set_inspect_state`, and `engine_capture_screenshot_png` (`EngineBridge.inspectTree`, `setInspectState`, `captureScreenshot`) in `zenafx-web`.
