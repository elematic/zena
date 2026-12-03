# ZenaFX Headless Driver, Screenshots, and DevTools

## Overview

`zfx` provides four headless testing and automation modes alongside two interactive diagnostic flags, all backed by a single `DriverSession` over `GuestScene`, `PlatformRuntime`, `RenderCore`, and `vello_cpu`:

| Mode                 | Command                                  | Target                                                                                                                       |
| :------------------- | :--------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------- |
| One-shot screenshot  | `zfx screenshot <app.wasm> -o <out.png>` | Render any compiled app to PNG, optionally running JSON or `.wasm` actions and dumping the render tree                       |
| Wasm driver runner   | `zfx drive <app.wasm> <driver.wasm>`     | Run a separate `.wasm` driver component speaking `zenafx:host/driver@0.1.0` against an unmodified `<app.wasm>`               |
| HTTP+JSON server     | `zfx driver <app.wasm> [--port 0]`       | Expose a local WebDriver-style HTTP+JSON server on `127.0.0.1`                                                               |
| In-process Zena test | `zfx --test <test.wasm>`                 | Run a `zena:test` component that mounts views directly on `zenafx:host/scene` and drives them via `zenafx:host/driver@0.1.0` |
| Live diagnostics     | `zfx --app <app.wasm> --inspect --perf`  | Toggle box-model inspection (`Ctrl/Cmd+Shift+I`) and print per-frame stage timings to stderr                                 |

## CLI Reference

### `zfx screenshot`

```sh
zfx screenshot <app.wasm> -o <out.png> \
  [--width 1280] [--height 800] [--scale 1.0] \
  [--actions <script.json|driver.wasm>] \
  [--dump-tree <tree.json>] \
  [--with-chrome] [--chrome <chrome.wasm>] [--platform <platform.wasm>] \
  [--font-dir <dir>] [--perf] [--allow-wasm] [--dir <HOST[::GUEST]>] [-- args...]
```

Loads `<app.wasm>`, settles the initial frame, runs `--actions` when provided, paints one final frame, and writes an unpremultiplied RGBA8 PNG to `-o`. When `--actions` ends with `.wasm`, `zfx` executes it as a driver component speaking `zenafx:host/driver@0.1.0` in a separate isolated store; otherwise it parses the file as a JSON array of actions.

### `zfx drive`

```sh
zfx drive <app.wasm> <driver.wasm> \
  [--width 1280] [--height 800] [--scale 1.0] \
  [--with-chrome] [--chrome <chrome.wasm>] [--platform <platform.wasm>] \
  [--font-dir <dir>] [--perf] [--allow-wasm] [--dir <HOST[::GUEST]>] [-- args...]
```

Loads `<app.wasm>` in its normal isolated store (with no driver capability), settles the initial frame, and runs `<driver.wasm>` in a second store linked to `zenafx:host/driver@0.1.0` and WASI CLI/clocks/random. Exits with the status code reported via `driver.set-exit-code` (`0` by default).

### `zfx driver`

```sh
zfx driver <app.wasm> [--port 0] \
  [--width 1280] [--height 800] [--scale 1.0] \
  [--with-chrome] [--chrome <chrome.wasm>] [--platform <platform.wasm>] \
  [--font-dir <dir>] [--allow-wasm] [--dir <HOST[::GUEST]>] [-- args...]
```

Binds `127.0.0.1:<port>` (picking an ephemeral port when `--port 0`), prints `{"port":<N>}` on line 1 of stdout, and serves HTTP+JSON requests until `POST /shutdown` or termination.

### `zfx --test`

```sh
zfx --test <test.wasm> [--platform <platform.wasm>] [--font-dir <dir>] [--allow-wasm] [--dir <HOST[::GUEST]>]
```

Links `zenafx:host/{scene,events,style,driver}` into a single test component so Zena tests using `TestHost` (`zenafx-ui/testing/test_host`) can mount `View` instances directly, mutate `@signal` state, drive asynchronous pointer and keyboard events, and assert scene or PNG snapshots.

### `--inspect` and `--perf`

- `--inspect` starts windowed `zfx --app` with Inspect Mode active. Pressing `Ctrl+Shift+I` (or `Cmd+Shift+I` on macOS) toggles Inspect Mode at runtime. While active, hovering paints green padding bands, a blue content box, and a border outline over the hit node; left-clicking prints the node's ancestor path, bounding box, content size, padding, scroll reach, resolved style, text, and flags to stderr.
- `--perf` prints a per-frame timing breakdown to stderr:

```text
[zfx perf] frame #2 (900x600 @1.00x): 0.40ms [solve 0.08ms, list 0.01ms, raster 0.30ms, present 0.00ms] nodes=19/19 quads=10 glyphs=6 solves=3 writes=22 entries=2
```

## Actions JSON Format (`--actions <script.json>`)

An actions file is a JSON array of objects tagged by the `"action"` field. Every input action settles pending event deliveries and dirty frames before the next action runs.

```json
[
  {"action": "resize", "width": 900, "height": 600, "scale": 2.0},
  {"action": "click_text", "text": "Increment", "exact": true},
  {"action": "click", "x": 220, "y": 24},
  {"action": "type", "text": "hello zena"},
  {"action": "key", "key": "Enter"},
  {"action": "inspect_highlight", "x": 220, "y": 24},
  {"action": "screenshot", "path": "step-1.png"}
]
```

| `action`            | Fields                                                                                        | Behavior                                                                             |
| :------------------ | :-------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------- |
| `resize`            | `width: u32`, `height: u32`, `scale?: f32`                                                    | Resizes the headless viewport, updates text scale when provided, and settles         |
| `move`              | `x: f32`, `y: f32`                                                                            | Moves the pointer in window coordinates                                              |
| `click`             | `x: f32`, `y: f32`                                                                            | Moves to `(x, y)`, presses primary button (`0`), and releases                        |
| `click_text`        | `text: string`, `exact?: bool` (default `false`)                                              | Finds the first placed node matching `text` and clicks its center                    |
| `double_click`      | `x: f32`, `y: f32`                                                                            | Sends two consecutive primary clicks at `(x, y)`                                     |
| `drag`              | `x: f32`, `y: f32`, `x2: f32`, `y2: f32`, `steps?: u32` (default `8`)                         | Presses at `(x, y)`, interpolates `steps` moves to `(x2, y2)`, and releases          |
| `wheel`             | `x: f32`, `y: f32`, `dx: f32`, `dy: f32`                                                      | Dispatches a wheel delta at `(x, y)`                                                 |
| `key`               | `key: string`, `code?: string`, `shift?: bool`, `control?: bool`, `alt?: bool`, `meta?: bool` | Presses and releases a W3C-named key (such as `"Enter"`, `"Tab"`, `"Escape"`, `"a"`) |
| `type`              | `text: string`                                                                                | Dispatches key down/up pairs with `text` for each Unicode scalar value               |
| `wait_ms`           | `ms: u64`                                                                                     | Sleeps `ms` milliseconds and settles                                                 |
| `inspect_highlight` | `x: f32`, `y: f32`                                                                            | Hit-tests `(x, y)` and enables the DevTools box-model highlight on that node         |
| `screenshot`        | `path: string`                                                                                | Renders a frame and saves an intermediate PNG to `path`                              |

## Render Tree JSON Format (`--dump-tree` and `GET /inspect`)

`--dump-tree <tree.json>` and `GET /inspect` emit an `InspectTree` object listing all live render nodes reachable from the root in breadth-first order:

```json
{
  "width": 640,
  "height": 400,
  "scale": 1.0,
  "nodes": [
    {
      "id": 1,
      "parent": null,
      "children": [2, 3],
      "kind": "box",
      "bounds": {"x": 0.0, "y": 0.0, "width": 640.0, "height": 400.0},
      "padding": {"top": 0.0, "right": 0.0, "bottom": 0.0, "left": 0.0},
      "scroll_x": 0.0,
      "scroll_y": 0.0,
      "reach_x": 0.0,
      "reach_y": 0.0,
      "text": null,
      "background": "#f7f8fa",
      "border_color": null,
      "border_width": 0.0,
      "corner_radius": 0.0,
      "focusable": false,
      "editable": false,
      "unselectable": false,
      "hovered": false,
      "pressed": false,
      "focused": false,
      "spilled": false
    }
  ]
}
```

### `InspectTree` Fields

| Field    | Type            | Description                                                     |
| :------- | :-------------- | :-------------------------------------------------------------- |
| `width`  | `u32`           | Viewport width in physical pixels                               |
| `height` | `u32`           | Viewport height in physical pixels                              |
| `scale`  | `f32`           | Display scale factor                                            |
| `nodes`  | `InspectNode[]` | Live render nodes in breadth-first order starting from the root |

### `InspectNode` Fields

| Field                                      | Type                            | Description                                                        |
| :----------------------------------------- | :------------------------------ | :----------------------------------------------------------------- |
| `id`                                       | `u32`                           | Render node ID                                                     |
| `parent`                                   | `u32 \| null`                   | Parent render node ID, or `null` for the root                      |
| `children`                                 | `u32[]`                         | Ordered child render node IDs                                      |
| `kind`                                     | `"box" \| "flow" \| "text"`     | Node layout/content kind                                           |
| `bounds`                                   | `{x, y, width, height} \| null` | Solved rectangle in window coordinates, or `null` if unplaced      |
| `padding`                                  | `{top, right, bottom, left}`    | Edge padding in pixels                                             |
| `scroll_x`, `scroll_y`                     | `f32`                           | Current scroll offsets                                             |
| `reach_x`, `reach_y`                       | `f32`                           | Maximum scrollable distance on each axis                           |
| `text`                                     | `string \| null`                | Text content for `text` nodes or joined text for `flow` containers |
| `background`                               | `string \| null`                | Hex color (`#rrggbb` or `#rrggbbaa`) for filled boxes              |
| `border_color`                             | `string \| null`                | Border hex color, or `null` when unset                             |
| `border_width`                             | `f32`                           | Uniform border width in pixels                                     |
| `corner_radius`                            | `f32`                           | Uniform corner radius in pixels                                    |
| `focusable`, `editable`, `unselectable`    | `bool`                          | Interaction capabilities                                           |
| `hovered`, `pressed`, `focused`, `spilled` | `bool`                          | Live host state flags (`spilled` indicates clipped overflow)       |

## HTTP+JSON Driver API (`zfx driver`)

Every JSON error response returns `{"error":"<message>"}` with an appropriate HTTP status (`400`, `404`, or `500`).

| Method         | Path              | Request Body                                                                                       | Response                                                                                                            |
| :------------- | :---------------- | :------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------ |
| `GET`          | `/health`         | none                                                                                               | `{"ok": true}`                                                                                                      |
| `POST`         | `/frame`          | `{width?, height?, scale?}`                                                                        | `FramePerf` JSON                                                                                                    |
| `POST`         | `/settle`         | `{}`                                                                                               | `FramePerf` JSON                                                                                                    |
| `POST`         | `/pointer`        | `{action: "move"\|"down"\|"up"\|"click"\|"double_click"\|"drag", x, y, x2?, y2?, steps?, button?}` | `FramePerf` JSON                                                                                                    |
| `POST`         | `/wheel`          | `{x, y, dx, dy}`                                                                                   | `FramePerf` JSON                                                                                                    |
| `POST`         | `/key`            | `{action?: "press"\|"down"\|"up", key, code?, text?, shift?, control?, alt?, meta?}`               | `FramePerf` JSON                                                                                                    |
| `POST`         | `/type`           | `{text}`                                                                                           | `FramePerf` JSON                                                                                                    |
| `POST`         | `/query`          | `{text?, exact?}`                                                                                  | `{"nodes": InspectNode[]}`                                                                                          |
| `GET`          | `/inspect`        | none                                                                                               | `InspectTree` JSON                                                                                                  |
| `POST`         | `/inspect`        | `{id?, x?, y?, highlight?: bool}`                                                                  | `{"node": InspectNode \| null}` (or `InspectTree` when neither `id` nor `(x, y)` is set)                            |
| `GET`          | `/snapshot/scene` | none                                                                                               | Deterministic text scene tree (`text/plain`)                                                                        |
| `GET` / `POST` | `/screenshot`     | `{path?, golden?, max_diff_ratio?, update?}`                                                       | `image/png` bytes when empty, `{"path": ...}` when `path` is given, or `ScreenshotDiff` JSON when `golden` is given |
| `GET`          | `/metrics`        | none                                                                                               | Last `FramePerf` JSON                                                                                               |
| `POST`         | `/shutdown`       | `{}`                                                                                               | `{"ok": true}`, then exits the server                                                                               |

## Wasm Driver Interface (`zenafx:host/driver@0.1.0`)

Declared in `packages/zenafx/wit/zenafx.wit`. A standalone driver component imports only `zenafx:host/driver@0.1.0` (plus WASI `cli`/`clocks`) and exports `zenafx:host/app@0.1.0`:

```wit
package zenafx:driver-script@0.1.0;

world driver-script {
  import zenafx:host/driver@0.1.0;
  import wasi:clocks/monotonic-clock@0.3.0;
  import wasi:cli/stdout@0.3.0;
  import wasi:cli/stderr@0.3.0;

  export zenafx:host/app@0.1.0;
}
```

In Zena, `zenafx-ui/testing/driver_script` wraps `zenafx:host/driver@0.1.0` without importing `zenafx:host/scene`:

```zena
import {suite, test} from 'zena:test';
import {isTrue} from 'zena:assert';
import {DriverScript, runDriverTests} from 'zenafx-ui/testing/driver_script';

let tests = suite('button e2e', () => {
  test('increments count on click', async () => {
    let driver = new DriverScript();
    isTrue(driver.sceneSnapshot().contains('"0"'));
    await driver.clickText('Add');
    isTrue(driver.sceneSnapshot().contains('"1"'));
  });
});

export async function main(): Future<void> {
  await runDriverTests([tests]);
}
```

Compile and run against any target component:

```sh
./target/release/zena build script.zena -o script.wasm --target component --wit driver_script.wit --world driver-script
./target/release/zfx drive app.wasm script.wasm --width 640 --height 400
./target/release/zfx screenshot app.wasm --actions script.wasm -o after.png
```
