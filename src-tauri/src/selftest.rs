//! Proves the prompter is hidden in the user's own OBS setup.
//!
//! 1. Fill the prompter with a solid marker colour.
//! 2. Ask OBS for a screenshot of the program scene and count marker pixels (hidden phase).
//! 3. Briefly allow capture and screenshot again (control phase): this proves the scene actually
//!    shows the part of the screen where the prompter sits, so a "pass" means something.
//! 4. Hide the window from capture again and report.
//!
//! The control phase makes the prompter visible to OBS for about a second, so the test refuses
//! to run while OBS is recording or streaming.

use crate::app::{self, now_ms, obs_request, update};
use crate::capture;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde::Serialize;
use serde_json::json;
use std::time::Duration;
use tauri::AppHandle;

#[derive(Debug, Clone, Serialize)]
pub struct SelfTestResult {
    /// "pass", "fail", "inconclusive" or "error".
    pub outcome: String,
    pub message: String,
    pub scene: Option<String>,
    pub hidden_pixels: u64,
    pub control_pixels: u64,
    pub at_ms: u64,
}

/// The marker colour, #FF00FF. Rare on screens and survives scaling well.
const MARKER: (u8, u8, u8) = (255, 0, 255);
/// Width OBS scales the screenshot to; enough detail, small payload.
const SHOT_WIDTH: u32 = 960;
/// Fewer marker pixels than this in the hidden phase counts as hidden.
const HIDDEN_MAX: u64 = 40;
/// The control phase must show at least this many marker pixels for the test to mean anything.
const CONTROL_MIN: u64 = 400;
const SETTLE: Duration = Duration::from_millis(700);

pub async fn run(app: AppHandle) {
    let busy = update(&app, |s| std::mem::replace(&mut s.self_test_running, true));
    if busy {
        return;
    }
    let result = match test(&app).await {
        Ok(r) => r,
        Err(e) => result("error", e, None, 0, 0),
    };
    // Whatever happened, leave the window hidden from capture and the marker off.
    if let Some(w) = app::main_window(&app) {
        let status = capture::protect(&w, true);
        update(&app, |s| s.capture = status);
    }
    update(&app, |s| {
        s.marker = false;
        s.self_test_running = false;
        s.self_test = Some(result);
    });
}

async fn test(app: &AppHandle) -> Result<SelfTestResult, String> {
    for (req, what) in [("GetRecordStatus", "recording"), ("GetStreamStatus", "streaming")] {
        let status = obs_request(app, req, json!({})).await?;
        if status["outputActive"].as_bool() == Some(true) {
            return Err(format!("OBS is {what}. Stop it first: the test briefly shows the prompter to OBS."));
        }
    }
    let scene = crate::obs::scene_name(&obs_request(app, "GetCurrentProgramScene", json!({})).await?)
        .ok_or("OBS did not report the current scene")?;

    app::show(app);
    update(app, |s| s.marker = true);
    tokio::time::sleep(SETTLE).await;
    let hidden = count_marker(&screenshot(app, &scene).await?)?;

    let window = app::main_window(app).ok_or("The prompter window is gone")?;
    capture::protect(&window, false);
    tokio::time::sleep(SETTLE).await;
    let control = screenshot(app, &scene).await;
    let status = capture::protect(&window, true);
    update(app, |s| s.capture = status);
    let control = count_marker(&control?)?;

    Ok(judge(hidden, control, scene))
}

fn judge(hidden: u64, control: u64, scene: String) -> SelfTestResult {
    if control < CONTROL_MIN {
        return result(
            "inconclusive",
            format!(
                "Scene \"{scene}\" does not show the part of the screen where StepCue is, so the test proves nothing. \
                 Move StepCue over the captured area, or test a scene with Display Capture."
            ),
            Some(scene),
            hidden,
            control,
        );
    }
    if hidden <= HIDDEN_MAX {
        result("pass", format!("Hidden in OBS scene \"{scene}\"."), Some(scene), hidden, control)
    } else {
        result(
            "fail",
            format!(
                "OBS scene \"{scene}\" can see the prompter. Its capture method ignores the Windows setting: \
                 in the source's properties, choose Capture Method \"Windows 10 (1903 and up)\" or DXGI, or capture only your editor's window."
            ),
            Some(scene),
            hidden,
            control,
        )
    }
}

fn result(outcome: &str, message: String, scene: Option<String>, hidden: u64, control: u64) -> SelfTestResult {
    SelfTestResult { outcome: outcome.into(), message, scene, hidden_pixels: hidden, control_pixels: control, at_ms: now_ms() }
}

async fn screenshot(app: &AppHandle, scene: &str) -> Result<Vec<u8>, String> {
    let v = obs_request(
        app,
        "GetSourceScreenshot",
        json!({ "sourceName": scene, "imageFormat": "png", "imageWidth": SHOT_WIDTH }),
    )
    .await?;
    let data = v["imageData"].as_str().ok_or("OBS returned no screenshot")?;
    let b64 = data.split_once(',').map(|(_, b)| b).unwrap_or(data);
    B64.decode(b64).map_err(|e| format!("Unreadable screenshot from OBS: {e}"))
}

/// Counts pixels close to the marker colour in a PNG.
pub fn count_marker(png_bytes: &[u8]) -> Result<u64, String> {
    let mut decoder = png::Decoder::new(png_bytes);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|e| format!("Unreadable screenshot: {e}"))?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).map_err(|e| format!("Unreadable screenshot: {e}"))?;
    let channels = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        other => return Err(format!("Unexpected screenshot colour type {other:?}")),
    };
    let near = |a: u8, b: u8| a.abs_diff(b) <= 40;
    Ok(buf[..info.buffer_size()]
        .chunks_exact(channels)
        .filter(|p| near(p[0], MARKER.0) && near(p[1], MARKER.1) && near(p[2], MARKER.2))
        .count() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_with(pixels: &[[u8; 3]], width: u32) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, width, pixels.len() as u32 / width);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&pixels.concat()).unwrap();
        }
        out
    }

    #[test]
    fn counts_marker_pixels_only() {
        let img = png_with(&[[255, 0, 255], [250, 10, 240], [0, 0, 0], [255, 255, 255]], 2);
        assert_eq!(count_marker(&img).unwrap(), 2);
    }

    #[test]
    fn verdicts() {
        assert_eq!(judge(0, 5000, "Code".into()).outcome, "pass");
        assert_eq!(judge(3000, 5000, "Code".into()).outcome, "fail");
        assert_eq!(judge(0, 10, "Webcam only".into()).outcome, "inconclusive");
    }
}
