//! Pure-Rust PNG encoding, decoding, and pixel-diff comparison for headless
//! ZenaFX screenshots and visual regression tests.

use std::io::Cursor;
use std::path::Path;

use anyhow::{Context as _, Result, anyhow};
use zenafx_render::paint::Painter;

/// Result of comparing a rendered frame against a golden PNG file.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ScreenshotDiff {
    pub matched: bool,
    pub diff_pixels: u32,
    pub total_pixels: u32,
    pub diff_ratio: f32,
    pub width: u32,
    pub height: u32,
    pub message: String,
}

/// Encode an unpremultiplied RGBA8 buffer (`width * height * 4` bytes) as PNG.
pub fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>> {
    let expected = (width as usize) * (height as usize) * 4;
    if rgba.len() != expected {
        return Err(anyhow!(
            "RGBA buffer length mismatch: got {}, expected {} ({width}x{height}x4)",
            rgba.len(),
            expected
        ));
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .context("failed to write PNG header")?;
        writer
            .write_image_data(rgba)
            .context("failed to write PNG image data")?;
    }
    Ok(out)
}

/// Encode the current contents of a [`Painter`] as an RGBA8 PNG.
pub fn painter_to_png(painter: &Painter) -> Result<Vec<u8>> {
    let (w, h) = painter.size();
    let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
    painter.blit_rgba_unpremul(&mut rgba);
    encode_rgba_png(w as u32, h as u32, &rgba)
}

/// Decode a PNG byte slice into `(width, height, rgba8_bytes)`.
pub fn decode_rgba_png(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>)> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = decoder
        .read_info()
        .context("failed to read PNG header")?;
    let mut buf = vec![0u8; reader.output_buffer_size().unwrap_or(0)];
    let info = reader
        .next_frame(&mut buf)
        .context("failed to decode PNG frame")?;
    let data = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for px in data.chunks_exact(3) {
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for px in data.chunks_exact(2) {
                out.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for &v in data {
                out.extend_from_slice(&[v, v, v, 255]);
            }
            out
        }
        other => {
            return Err(anyhow!("unsupported PNG color type: {other:?}"));
        }
    };
    Ok((info.width, info.height, rgba))
}

/// Compare two RGBA8 buffers of equal dimensions. Returns `(diff_pixels, diff_rgba)`
/// where mismatched pixels are highlighted in magenta/red over a dimmed copy of `actual`.
pub fn diff_rgba(
    expected: &[u8],
    actual: &[u8],
    width: u32,
    height: u32,
    channel_tolerance: u8,
) -> (u32, Vec<u8>) {
    let mut diff_pixels: u32 = 0;
    let mut diff = vec![0u8; (width as usize) * (height as usize) * 4];
    for ((exp, act), out) in expected
        .chunks_exact(4)
        .zip(actual.chunks_exact(4))
        .zip(diff.chunks_exact_mut(4))
    {
        let mismatched = (0..4).any(|c| exp[c].abs_diff(act[c]) > channel_tolerance);
        if mismatched {
            diff_pixels += 1;
            out[0] = 255;
            out[1] = 40;
            out[2] = 90;
            out[3] = 255;
        } else {
            out[0] = act[0] / 3;
            out[1] = act[1] / 3;
            out[2] = act[2] / 3;
            out[3] = 255;
        }
    }
    (diff_pixels, diff)
}

/// Compare `painter` against `golden_path`.
///
/// When `update` is true (or `UPDATE_SNAPSHOTS=1` is set in the environment),
/// writes the rendered PNG to `golden_path` and returns a matched result.
/// On mismatch, writes sibling `.actual.png` and `.diff.png` artifacts alongside
/// `golden_path` for inspection.
pub fn compare_painter_to_golden(
    painter: &Painter,
    golden_path: &Path,
    max_diff_ratio: f32,
    channel_tolerance: u8,
    update: bool,
) -> Result<ScreenshotDiff> {
    let (w, h) = painter.size();
    let width = w as u32;
    let height = h as u32;
    let total_pixels = width * height;
    let mut actual = vec![0u8; (total_pixels as usize) * 4];
    painter.blit_rgba_unpremul(&mut actual);

    let env_update = std::env::var("UPDATE_SNAPSHOTS")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    if update || env_update {
        if let Some(parent) = golden_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let png = encode_rgba_png(width, height, &actual)?;
        std::fs::write(golden_path, png)?;
        return Ok(ScreenshotDiff {
            matched: true,
            diff_pixels: 0,
            total_pixels,
            diff_ratio: 0.0,
            width,
            height,
            message: format!("updated golden screenshot {}", golden_path.display()),
        });
    }

    if !golden_path.exists() {
        let actual_path = sibling_artifact(golden_path, "actual.png");
        if let Some(parent) = actual_path.parent()
            && !parent.as_os_str().is_empty()
        {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&actual_path, encode_rgba_png(width, height, &actual)?);
        return Ok(ScreenshotDiff {
            matched: false,
            diff_pixels: total_pixels,
            total_pixels,
            diff_ratio: 1.0,
            width,
            height,
            message: format!(
                "golden screenshot missing at {} (wrote {}; re-run with UPDATE_SNAPSHOTS=1 to create)",
                golden_path.display(),
                actual_path.display()
            ),
        });
    }

    let golden_bytes = std::fs::read(golden_path)
        .with_context(|| format!("failed to read golden screenshot {}", golden_path.display()))?;
    let (gw, gh, expected) = decode_rgba_png(&golden_bytes)?;
    if gw != width || gh != height {
        let actual_path = sibling_artifact(golden_path, "actual.png");
        let _ = std::fs::write(&actual_path, encode_rgba_png(width, height, &actual)?);
        return Ok(ScreenshotDiff {
            matched: false,
            diff_pixels: total_pixels,
            total_pixels,
            diff_ratio: 1.0,
            width,
            height,
            message: format!(
                "screenshot dimension mismatch: expected {gw}x{gh}, got {width}x{height} (wrote {})",
                actual_path.display()
            ),
        });
    }

    let (diff_pixels, diff_buf) = diff_rgba(&expected, &actual, width, height, channel_tolerance);
    let diff_ratio = if total_pixels == 0 {
        0.0
    } else {
        (diff_pixels as f32) / (total_pixels as f32)
    };
    let matched = diff_ratio <= max_diff_ratio;
    let message = if matched {
        format!(
            "matched {} ({diff_pixels}/{total_pixels} pixels, {:.4}%)",
            golden_path.display(),
            diff_ratio * 100.0
        )
    } else {
        let actual_path = sibling_artifact(golden_path, "actual.png");
        let diff_path = sibling_artifact(golden_path, "diff.png");
        let _ = std::fs::write(&actual_path, encode_rgba_png(width, height, &actual)?);
        let _ = std::fs::write(&diff_path, encode_rgba_png(width, height, &diff_buf)?);
        format!(
            "screenshot mismatch against {}: {diff_pixels}/{total_pixels} pixels ({:.3}% > {:.3}%); wrote {} and {}",
            golden_path.display(),
            diff_ratio * 100.0,
            max_diff_ratio * 100.0,
            actual_path.display(),
            diff_path.display()
        )
    };

    Ok(ScreenshotDiff {
        matched,
        diff_pixels,
        total_pixels,
        diff_ratio,
        width,
        height,
        message,
    })
}

fn sibling_artifact(golden: &Path, suffix: &str) -> std::path::PathBuf {
    let stem = golden
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("screenshot");
    golden.with_file_name(format!("{stem}.{suffix}"))
}
