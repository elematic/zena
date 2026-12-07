//! Native CLI client for mounting ZenaFX micro-apps inline or fullscreen inside
//! a ZenaFX terminal over the `ZFX;` APC protocol (both locally and over SSH).
//!
//! When `zfx` runs inside a ZenaFX terminal (`TERM_PROGRAM=zenafx`) — or when
//! `--inline` / `--fullscreen` is passed explicitly — this module probes the
//! terminal, checks the client's SHA-256 cache, transfers the `.wasm` bytes
//! only on a cache miss, relays bidirectional messages, and exits with the
//! micro-app's reported `done(exit-code, ...)` status.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context as _, Result, bail};

use crate::loader::embed::sha256_hex;

/// Display mode requested for the embedded micro-app.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum InlineMode {
    Inline,
    Fullscreen,
}

impl InlineMode {
    fn as_str(self) -> &'static str {
        match self {
            InlineMode::Inline => "inline",
            InlineMode::Fullscreen => "fullscreen",
        }
    }
}

/// Options for mounting a micro-app over the terminal APC protocol.
#[derive(Clone, Debug)]
pub struct InlineOptions {
    pub mode: InlineMode,
    pub title: Option<String>,
    pub init: Option<String>,
    pub height_px: u32,
    pub detach: bool,
}

/// Whether the current process environment indicates a ZenaFX terminal session.
pub fn is_zenafx_terminal_env() -> bool {
    std::env::var("TERM_PROGRAM")
        .map(|v| v == "zenafx")
        .unwrap_or(false)
}

/// Run a `.wasm` micro-app inside the controlling ZenaFX terminal and return
/// the micro-app's exit code.
#[cfg(unix)]
pub fn run_inline_microapp(wasm_path: &Path, options: &InlineOptions) -> Result<i32> {
    use std::io::Write as _;
    use std::time::{Duration, Instant};

    let wasm_bytes = std::fs::read(wasm_path)
        .with_context(|| format!("could not read micro-app {}", wasm_path.display()))?;
    let sha = sha256_hex(&wasm_bytes);
    let title = options.title.clone().unwrap_or_else(|| {
        wasm_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Micro-app")
            .to_owned()
    });
    let app_id = format!("app-{}-{}", std::process::id(), &sha[..8]);

    let tty = TtySession::open()?;
    let mut buf: Vec<u8> = Vec::new();

    if !options.detach {
        tty.write_apc("a=probe", "")?;
        let probe = tty.read_apc_frame(&mut buf, Duration::from_secs(2))?;
        let Some((params, _)) = probe else {
            bail!("terminal did not respond to ZFX probe");
        };
        if params.get("a").map(String::as_str) != Some("probe") {
            bail!("unexpected ZFX probe response");
        }
    }

    let mut cached = false;
    if !options.detach {
        tty.write_apc(&format!("a=query,h={sha}"), "")?;
        if let Some((params, _)) = tty.read_apc_frame(&mut buf, Duration::from_secs(2))?
            && params.get("a").map(String::as_str) == Some("query")
            && params.get("ok").map(String::as_str) == Some("1")
        {
            cached = true;
        }
    }

    let mut header_parts = vec![
        "a=open".to_owned(),
        format!("id={app_id}"),
        format!("m={}", options.mode.as_str()),
        format!("h={sha}"),
        format!("t={}", base64_encode(title.as_bytes())),
    ];
    if let Some(ref init) = options.init
        && !init.is_empty()
    {
        header_parts.push(format!("init={}", base64_encode(init.as_bytes())));
    }
    if options.height_px > 0 {
        header_parts.push(format!("px={}", options.height_px));
    }
    if options.detach {
        header_parts.push("noreply=1".to_owned());
    }

    if cached {
        tty.write_apc(&header_parts.join(","), "")?;
    } else {
        let b64_wasm = base64_encode(&wasm_bytes);
        let chunk_size = 4096usize;
        let chunks: Vec<&str> = if b64_wasm.is_empty() {
            vec![""]
        } else {
            b64_wasm
                .as_bytes()
                .chunks(chunk_size)
                .map(|c| std::str::from_utf8(c).expect("base64 is valid ASCII"))
                .collect()
        };
        let first_more = if chunks.len() > 1 { "1" } else { "0" };
        header_parts.push(format!("c={first_more}"));
        tty.write_apc(&header_parts.join(","), chunks[0])?;
        for (idx, chunk) in chunks.iter().enumerate().skip(1) {
            let more = if idx + 1 < chunks.len() { "1" } else { "0" };
            tty.write_apc(&format!("a=chunk,id={app_id},c={more}"), chunk)?;
        }
    }

    if options.detach {
        return Ok(0);
    }

    let Some((opened_params, _)) = tty.read_apc_frame(&mut buf, Duration::from_secs(15))? else {
        bail!("timed out waiting for micro-app mount confirmation");
    };
    if opened_params.get("a").map(String::as_str) != Some("open") {
        bail!("unexpected response while waiting for micro-app mount");
    }
    if opened_params.get("ok").map(String::as_str) != Some("1") {
        let err_b64 = opened_params.get("err").map(String::as_str).unwrap_or("");
        let err = base64_decode(err_b64)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_else(|| "unknown error".to_owned());
        bail!("failed to mount micro-app: {err}");
    }

    let mut stdout = std::io::stdout();
    let deadline = Instant::now() + Duration::from_secs(3600);
    let exit_code: i32 = loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break 1;
        }
        let Some((params, payload)) = tty.read_apc_frame(&mut buf, remaining)? else {
            break 1;
        };
        if params.get("id").map(String::as_str) != Some(app_id.as_str()) {
            continue;
        }
        match params.get("a").map(String::as_str) {
            Some("msg") => {
                stdout.write_all(&payload)?;
                stdout.write_all(b"\n")?;
                stdout.flush()?;
            }
            Some("close") => {
                break params
                    .get("code")
                    .and_then(|c| c.parse::<i32>().ok())
                    .unwrap_or(0);
            }
            _ => {}
        }
    };

    // RAII guard restores termios and closes `/dev/tty`.
    drop(tty);
    Ok(exit_code)
}

#[cfg(not(unix))]
pub fn run_inline_microapp(_wasm_path: &Path, _options: &InlineOptions) -> Result<i32> {
    bail!("terminal inline micro-app hosting is currently supported on Unix (macOS/Linux) only")
}

#[cfg(unix)]
struct TtySession {
    fd: std::os::unix::io::RawFd,
    saved: libc::termios,
}

#[cfg(unix)]
impl TtySession {
    fn open() -> Result<Self> {
        use std::ffi::CString;

        let path = CString::new("/dev/tty").unwrap();
        let fd = unsafe { libc::open(path.as_ptr(), libc::O_RDWR | libc::O_NOCTTY) };
        if fd < 0 {
            bail!(
                "could not open /dev/tty: {}",
                std::io::Error::last_os_error()
            );
        }

        let mut saved: libc::termios = unsafe { std::mem::zeroed() };
        if unsafe { libc::tcgetattr(fd, &mut saved) } != 0 {
            let err = std::io::Error::last_os_error();
            unsafe { libc::close(fd) };
            bail!("tcgetattr(/dev/tty) failed: {err}");
        }

        // Disable canonical line buffering and local echo so APC replies from
        // the terminal are read cleanly without printing to the screen, while
        // preserving output post-processing (`OPOST`/`ONLCR`) so normal CLI
        // stdout/stderr lines below the inline GUI render without stair-stepping.
        let mut raw = saved;
        raw.c_lflag &= !(libc::ICANON | libc::ECHO);
        raw.c_iflag &= !(libc::ICRNL | libc::IXON);
        raw.c_cc[libc::VMIN] = 1;
        raw.c_cc[libc::VTIME] = 0;
        if unsafe { libc::tcsetattr(fd, libc::TCSANOW, &raw) } != 0 {
            let err = std::io::Error::last_os_error();
            unsafe { libc::close(fd) };
            bail!("tcsetattr(/dev/tty) failed: {err}");
        }

        Ok(Self { fd, saved })
    }

    fn write_all(&self, mut data: &[u8]) -> Result<()> {
        while !data.is_empty() {
            let n =
                unsafe { libc::write(self.fd, data.as_ptr().cast::<libc::c_void>(), data.len()) };
            if n < 0 {
                let err = std::io::Error::last_os_error();
                if err.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                bail!("write(/dev/tty) failed: {err}");
            }
            data = &data[n as usize..];
        }
        Ok(())
    }

    fn write_apc(&self, header: &str, payload: &str) -> Result<()> {
        let mut frame = Vec::with_capacity(header.len() + payload.len() + 12);
        frame.extend_from_slice(b"\x1b_ZFX;");
        frame.extend_from_slice(header.as_bytes());
        if !payload.is_empty() {
            frame.push(b';');
            frame.extend_from_slice(payload.as_bytes());
        }
        frame.extend_from_slice(b"\x1b\\");
        self.write_all(&frame)
    }

    fn read_apc_frame(
        &self,
        buf: &mut Vec<u8>,
        timeout: std::time::Duration,
    ) -> Result<Option<(HashMap<String, String>, Vec<u8>)>> {
        use std::time::Instant;

        let deadline = Instant::now() + timeout;
        let mut tmp = [0u8; 4096];

        loop {
            if let Some(frame) = extract_apc_frame(buf) {
                return Ok(Some(frame));
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Ok(None);
            }
            // Use `select(2)` rather than `poll(2)`: on macOS (XNU), `poll()` on
            // `/dev/tty` returns `POLLNVAL` immediately instead of waiting for
            // readable bytes.
            if self.fd >= libc::FD_SETSIZE as i32 {
                bail!("tty file descriptor {} exceeds FD_SETSIZE", self.fd);
            }
            let mut readfds: libc::fd_set = unsafe { std::mem::zeroed() };
            unsafe {
                libc::FD_ZERO(&mut readfds);
                libc::FD_SET(self.fd, &mut readfds);
            }
            let mut tv = libc::timeval {
                tv_sec: remaining.as_secs().min(i64::MAX as u64) as libc::time_t,
                tv_usec: remaining.subsec_micros() as libc::suseconds_t,
            };
            let rc = unsafe {
                libc::select(
                    self.fd + 1,
                    &mut readfds,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    &mut tv,
                )
            };
            if rc < 0 {
                let err = std::io::Error::last_os_error();
                if err.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                bail!("select(/dev/tty) failed: {err}");
            }
            if rc == 0 {
                return Ok(None);
            }
            let n =
                unsafe { libc::read(self.fd, tmp.as_mut_ptr().cast::<libc::c_void>(), tmp.len()) };
            if n < 0 {
                let err = std::io::Error::last_os_error();
                if err.kind() == std::io::ErrorKind::Interrupted
                    || err.kind() == std::io::ErrorKind::WouldBlock
                {
                    continue;
                }
                bail!("read(/dev/tty) failed: {err}");
            }
            if n == 0 {
                return Ok(None);
            }
            buf.extend_from_slice(&tmp[..n as usize]);
        }
    }
}

#[cfg(unix)]
impl Drop for TtySession {
    fn drop(&mut self) {
        unsafe {
            libc::tcsetattr(self.fd, libc::TCSADRAIN, &self.saved);
            libc::close(self.fd);
        }
    }
}

/// Extract the first complete `ESC _ ZFX;<header>[;<b64>] ESC \` frame from
/// `buf`, consuming bytes up through its terminator.
fn extract_apc_frame(buf: &mut Vec<u8>) -> Option<(HashMap<String, String>, Vec<u8>)> {
    const START: &[u8] = b"\x1b_ZFX;";
    const END: &[u8] = b"\x1b\\";

    let start = find_subslice(buf, START)?;
    let body_start = start + START.len();
    let rel_end = find_subslice(&buf[body_start..], END)?;
    let body_end = body_start + rel_end;
    let body = buf[body_start..body_end].to_vec();
    buf.drain(..body_end + END.len());

    let text = String::from_utf8_lossy(&body);
    let (header, payload_b64) = match text.split_once(';') {
        Some((h, p)) => (h, p),
        None => (text.as_ref(), ""),
    };
    let mut params = HashMap::new();
    for pair in header.split(',') {
        if let Some((k, v)) = pair.split_once('=') {
            params.insert(k.to_owned(), v.to_owned());
        }
    }
    let payload = if payload_b64.is_empty() {
        Vec::new()
    } else {
        base64_decode(payload_b64).unwrap_or_default()
    };
    Some((params, payload))
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

const B64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard RFC 4648 base64 encoder.
pub fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_ALPHABET[((n >> 18) & 0x3f) as usize] as char);
        out.push(B64_ALPHABET[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_ALPHABET[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_ALPHABET[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Standard RFC 4648 base64 decoder (ignores ASCII whitespace).
pub fn base64_decode(input: &str) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity((input.len() / 4) * 3);
    let mut quad = [0u8; 4];
    let mut qlen = 0usize;
    let mut pad = 0usize;

    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                pad += 1;
                0
            }
            _ => bail!("invalid base64 byte: 0x{b:02x}"),
        };
        quad[qlen] = val;
        qlen += 1;
        if qlen == 4 {
            let n = ((quad[0] as u32) << 18)
                | ((quad[1] as u32) << 12)
                | ((quad[2] as u32) << 6)
                | (quad[3] as u32);
            out.push(((n >> 16) & 0xff) as u8);
            if pad < 2 {
                out.push(((n >> 8) & 0xff) as u8);
            }
            if pad < 1 {
                out.push((n & 0xff) as u8);
            }
            qlen = 0;
            pad = 0;
        }
    }
    if qlen != 0 {
        bail!("truncated base64 input");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_roundtrips_binary_and_text() {
        for sample in [
            b"".as_slice(),
            b"a",
            b"ab",
            b"abc",
            b"staging",
            b"\x00\x01\x02\xff\xfe\xfd",
        ] {
            let enc = base64_encode(sample);
            let dec = base64_decode(&enc).expect("decode");
            assert_eq!(dec, sample);
        }
    }

    #[test]
    fn extract_apc_frame_parses_header_and_payload() {
        let mut buf = format!(
            "noise\x1b_ZFX;a=msg,id=app-1;{}\x1b\\tail",
            base64_encode(b"staging")
        )
        .into_bytes();
        let (params, payload) = extract_apc_frame(&mut buf).expect("frame");
        assert_eq!(params.get("a").map(String::as_str), Some("msg"));
        assert_eq!(params.get("id").map(String::as_str), Some("app-1"));
        assert_eq!(payload, b"staging");
        assert_eq!(buf, b"tail");
    }
}
