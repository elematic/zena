#!/usr/bin/env python3
"""Launch a ZenaFX micro-app inline (or fullscreen) inside a ZenaFX terminal.

Works identically in a local shell (macOS/Linux) and over SSH:
1. Probes the terminal with `ESC _ ZFX;a=probe ESC \\`.
2. Checks the client's SHA-256 micro-app cache with `a=query,h=<sha256>`.
3. On a cache hit, mounts instantly with zero byte transfer. On a miss, streams
   chunked base64 `.wasm` bytes so the terminal compiles and caches them.
4. Reads bidirectional `a=msg` and `a=close` frames over raw-mode TTY stdin and
   prints the micro-app's answer to stdout.
"""

import argparse
import base64
import hashlib
import os
import select
import sys
import termios
import time
import tty

ESC = b"\x1b"
APC_START = b"\x1b_ZFX;"
ST = b"\x1b\\"


def b64_text(s: str) -> str:
    return base64.b64encode(s.encode("utf-8")).decode("ascii")


def write_apc(fd: int, header: str, payload: str = "") -> None:
    if payload:
        frame = f"\x1b_ZFX;{header};{payload}\x1b\\".encode("ascii")
    else:
        frame = f"\x1b_ZFX;{header}\x1b\\".encode("ascii")
    view = memoryview(frame)
    while view:
        written = os.write(fd, view)
        view = view[written:]


def parse_apc(body: bytes) -> tuple[dict[str, str], bytes]:
    text = body.decode("ascii", errors="replace")
    if ";" in text:
        header, payload_str = text.split(";", 1)
    else:
        header, payload_str = text, ""
    params: dict[str, str] = {}
    for part in header.split(","):
        if "=" in part:
            k, v = part.split("=", 1)
            params[k] = v
    payload = base64.b64decode(payload_str) if payload_str else b""
    return params, payload


def read_apc_frame(fd: int, buf: bytearray, timeout: float) -> tuple[dict[str, str], bytes] | None:
    deadline = time.monotonic() + timeout
    while True:
        start = buf.find(APC_START)
        if start != -1:
            end = buf.find(ST, start + len(APC_START))
            if end != -1:
                body = bytes(buf[start + len(APC_START) : end])
                del buf[: end + len(ST)]
                return parse_apc(body)
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            return None
        rlist, _, _ = select.select([fd], [], [], remaining)
        if not rlist:
            return None
        chunk = os.read(fd, 4096)
        if not chunk:
            return None
        buf.extend(chunk)


def main() -> int:
    parser = argparse.ArgumentParser(description="Run a ZenaFX micro-app in a ZenaFX terminal.")
    parser.add_argument("wasm", help="Path to the compiled ZenaFX micro-app .wasm file")
    parser.add_argument("--title", default=None, help="Header title for the inline card")
    parser.add_argument("--init", default="", help="Initial UTF-8 payload passed to channel.init-data")
    parser.add_argument(
        "--mode",
        choices=["inline", "fullscreen"],
        default="inline",
        help="Display mode inside the terminal",
    )
    parser.add_argument("--height", type=int, default=0, help="Optional fixed height in pixels")
    parser.add_argument(
        "--detach",
        action="store_true",
        help="Mount and exit immediately without waiting for replies",
    )
    parser.add_argument(
        "--no-probe",
        action="store_true",
        help="Skip the initial ZFX capability probe",
    )
    args = parser.parse_args()

    with open(args.wasm, "rb") as f:
        wasm_bytes = f.read()

    sha = hashlib.sha256(wasm_bytes).hexdigest()
    title = args.title or os.path.basename(args.wasm)
    app_id = f"zfx-{os.getpid()}"

    tty_fd = os.open("/dev/tty", os.O_RDWR)
    old_attrs = termios.tcgetattr(tty_fd)
    buf = bytearray()
    try:
        tty.setraw(tty_fd)

        if not args.no_probe:
            write_apc(tty_fd, "a=probe")
            probe = read_apc_frame(tty_fd, buf, timeout=1.0)
            if probe is None or probe[0].get("a") != "probe":
                sys.stderr.write("Error: terminal did not respond to ZFX probe.\n")
                return 2

        cached = False
        if not args.detach:
            write_apc(tty_fd, f"a=query,h={sha}")
            q = read_apc_frame(tty_fd, buf, timeout=2.0)
            if q is not None and q[0].get("a") == "query" and q[0].get("ok") == "1":
                cached = True

        header_parts = [
            "a=open",
            f"id={app_id}",
            f"m={args.mode}",
            f"h={sha}",
            f"t={b64_text(title)}",
        ]
        if args.init:
            header_parts.append(f"init={b64_text(args.init)}")
        if args.height > 0:
            header_parts.append(f"px={args.height}")
        if args.detach:
            header_parts.append("noreply=1")

        if cached:
            write_apc(tty_fd, ",".join(header_parts))
        else:
            b64_wasm = base64.b64encode(wasm_bytes).decode("ascii")
            chunk_size = 4096
            chunks = [b64_wasm[i : i + chunk_size] for i in range(0, len(b64_wasm), chunk_size)]
            if not chunks:
                chunks = [""]
            first_more = "1" if len(chunks) > 1 else "0"
            write_apc(tty_fd, ",".join(header_parts + [f"c={first_more}"]), chunks[0])
            for idx in range(1, len(chunks)):
                more = "1" if idx + 1 < len(chunks) else "0"
                write_apc(tty_fd, f"a=chunk,id={app_id},c={more}", chunks[idx])

        if args.detach:
            return 0

        opened = read_apc_frame(tty_fd, buf, timeout=15.0)
        if opened is None or opened[0].get("a") != "open":
            sys.stderr.write("Error: timed out waiting for micro-app mount confirmation.\n")
            return 1
        if opened[0].get("ok") != "1":
            err = base64.b64decode(opened[0].get("err", "")).decode("utf-8", errors="replace")
            sys.stderr.write(f"Error: failed to mount micro-app: {err}\n")
            return 1

        messages: list[str] = []
        exit_code = 0
        while True:
            frame = read_apc_frame(tty_fd, buf, timeout=3600.0)
            if frame is None:
                exit_code = 1
                break
            params, payload = frame
            if params.get("id") != app_id:
                continue
            action = params.get("a")
            if action == "msg":
                messages.append(payload.decode("utf-8", errors="replace"))
            elif action == "close":
                try:
                    exit_code = int(params.get("code", "0"))
                except ValueError:
                    exit_code = 1
                break
    finally:
        termios.tcsetattr(tty_fd, termios.TCSADRAIN, old_attrs)
        os.close(tty_fd)

    for m in messages:
        sys.stdout.write(m + "\n")
    sys.stdout.flush()
    return exit_code


if __name__ == "__main__":
    sys.exit(main())
