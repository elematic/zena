## zenafx

### Added

- Top-level ZenaFX applications can now make outgoing HTTP requests via WASI 0.3
  `wasi:http/types@0.3.0` and `wasi:http/client@0.3.0` (`zena:fetch`) under a
  fail-closed host allowlist:
  - Native `zfx` accepts repeatable `--allow-http-host <host>` flags (including
    `driver`, `drive`, `screenshot`, `--app`, `--test`, and `--terminal`) backed
    by `ScopedHttpHooks` around `zena-runtime`'s pooled `HttpHooks`, returning
    `HTTP-request-denied` for any non-allowlisted host or when no hosts are
    granted.
  - `zenafx-web`'s `ZenaFxComponentRunner` accepts an opt-in
    `allowedHttpHosts: string[]` option (fail-closed by default) backed by
    `WasiHttpHost`.
  - Embedded micro-apps mounted via `zenafx:host/embed` are never linked with
    `wasi:http/*` and remain strictly zero-network-capability.
