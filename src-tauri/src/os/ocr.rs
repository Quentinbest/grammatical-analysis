use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub const DEFAULT_OCR_HOTKEY: &str = "Alt+S";
pub const PREF_OCR_HOTKEY: &str = "ocr_hotkey";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OcrObservation {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum OcrCaptureOutcome {
    #[serde(rename_all = "camelCase")]
    Recognized { text: String, latency_ms: u64 },
    Cancelled,
    #[serde(rename_all = "camelCase")]
    PermissionRequired { message: String },
}

#[derive(Debug, thiserror::Error)]
pub enum OcrError {
    #[error("screen recording permission required: {0}")]
    PermissionRequired(String),
    #[error("ocr capture failed: {0}")]
    CaptureFailed(String),
    #[error("ocr recognition failed: {0}")]
    RecognitionFailed(String),
}

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(target_os = "macos")]
extern "C" {
    fn ga_native_free_string(ptr: *mut std::ffi::c_char);
    fn ga_ocr_preflight_screen_capture() -> bool;
    fn ga_ocr_request_screen_capture() -> bool;
    fn ga_ocr_warmup();
    fn ga_ocr_recognize_image_file(
        path_utf8: *const std::ffi::c_char,
        out_error: *mut *mut std::ffi::c_char,
    ) -> *mut std::ffi::c_char;
    #[cfg(test)]
    fn ga_ocr_render_benchmark_png(
        path_utf8: *const std::ffi::c_char,
        left_text_utf8: *const std::ffi::c_char,
        right_text_utf8: *const std::ffi::c_char,
        width: std::ffi::c_int,
        height: std::ffi::c_int,
        dark_mode: bool,
    ) -> bool;
}

pub fn preflight_screen_recording_permission() -> bool {
    #[cfg(target_os = "macos")]
    unsafe {
        ga_ocr_preflight_screen_capture()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

pub fn request_screen_recording_permission() -> bool {
    #[cfg(target_os = "macos")]
    unsafe {
        ga_ocr_request_screen_capture()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// One-shot low-priority Vision warm-up to avoid the ~35s cold Neural Engine compile
/// on the user's first interactive OCR capture.
pub fn spawn_vision_warmup() {
    #[cfg(target_os = "macos")]
    {
        let _ = std::thread::Builder::new()
            .name("ga-vision-ocr-warmup".into())
            .spawn(|| unsafe {
                ga_ocr_warmup();
            });
    }
}

pub fn recognize_observations_from_image(path: &Path) -> Result<Vec<OcrObservation>, OcrError> {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::{CStr, CString};

        let path_str = path.to_string_lossy();
        let c_path = CString::new(path_str.as_ref())
            .map_err(|_| OcrError::RecognitionFailed("image path contains NUL byte".into()))?;
        let mut err_ptr: *mut std::ffi::c_char = std::ptr::null_mut();
        let json_ptr = unsafe { ga_ocr_recognize_image_file(c_path.as_ptr(), &mut err_ptr) };

        if !err_ptr.is_null() {
            let msg = unsafe { CStr::from_ptr(err_ptr) }
                .to_string_lossy()
                .into_owned();
            unsafe { ga_native_free_string(err_ptr) };
            if !json_ptr.is_null() {
                unsafe { ga_native_free_string(json_ptr) };
            }
            return Err(OcrError::RecognitionFailed(msg));
        }

        if json_ptr.is_null() {
            return Ok(Vec::new());
        }

        let json_str = unsafe { CStr::from_ptr(json_ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { ga_native_free_string(json_ptr) };

        serde_json::from_str::<Vec<OcrObservation>>(&json_str)
            .map_err(|e| OcrError::RecognitionFailed(format!("invalid Vision OCR JSON: {e}")))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        Err(OcrError::RecognitionFailed(
            "Apple Vision OCR is only available on macOS".into(),
        ))
    }
}

pub fn recognize_text_from_image(path: &Path) -> Result<String, OcrError> {
    let observations = recognize_observations_from_image(path)?;
    Ok(reconstruct_reading_order(&observations))
}

/// Reconstruct natural reading order from normalized Vision bounding boxes (`y=0` bottom, `y=1` top).
/// Detects 2-column layouts when observations split cleanly across the vertical midline, sorts lines
/// top-to-bottom and left-to-right, and rejoins soft-hyphenated line wraps (`anal-\nysis` -> `analysis`).
pub fn reconstruct_reading_order(observations: &[OcrObservation]) -> String {
    if observations.is_empty() {
        return String::new();
    }

    let mut left_col = Vec::new();
    let mut right_col = Vec::new();
    let mut spanning = Vec::new();

    for obs in observations {
        let right_edge = obs.x + obs.w;
        if right_edge <= 0.495 {
            left_col.push(obs);
        } else if obs.x >= 0.505 {
            right_col.push(obs);
        } else {
            spanning.push(obs);
        }
    }

    let is_two_column = left_col.len() >= 2
        && right_col.len() >= 2
        && spanning.len() * 2 <= observations.len();

    let ordered_lines = if is_two_column {
        let col_min_y = left_col
            .iter()
            .chain(right_col.iter())
            .map(|o| o.y)
            .fold(f64::INFINITY, f64::min);
        let col_max_y = left_col
            .iter()
            .chain(right_col.iter())
            .map(|o| o.y + o.h)
            .fold(f64::NEG_INFINITY, f64::max);
        let col_mid_y = (col_min_y + col_max_y) * 0.5;
        let mut top_spanning = Vec::new();
        let mut bottom_spanning = Vec::new();
        for obs in spanning {
            if obs.y + obs.h * 0.5 >= col_mid_y {
                top_spanning.push(obs);
            } else {
                bottom_spanning.push(obs);
            }
        }
        let mut combined = sort_column_lines(top_spanning);
        combined.extend(sort_column_lines(left_col));
        combined.extend(sort_column_lines(right_col));
        combined.extend(sort_column_lines(bottom_spanning));
        combined
    } else {
        sort_column_lines(observations.iter().collect())
    };

    join_lines_with_dehyphenation(&ordered_lines)
}

fn sort_column_lines(mut items: Vec<&OcrObservation>) -> Vec<String> {
    // Strictly transitive total order: sort descending by vertical midpoint, then ascending by x.
    items.sort_by(|a, b| {
        let ay = a.y + a.h * 0.5;
        let by = b.y + b.h * 0.5;
        by.total_cmp(&ay).then_with(|| a.x.total_cmp(&b.x))
    });

    let mut bands: Vec<(f64, f64, Vec<&OcrObservation>)> = Vec::new();
    for obs in items {
        if obs.text.trim().is_empty() {
            continue;
        }
        let mid_y = obs.y + obs.h * 0.5;
        if let Some((band_y, band_h, band_items)) = bands.last_mut() {
            let tol = band_h.min(obs.h).max(0.012) * 0.55;
            if (mid_y - *band_y).abs() <= tol {
                band_items.push(obs);
                continue;
            }
        }
        bands.push((mid_y, obs.h, vec![obs]));
    }

    let mut lines = Vec::with_capacity(bands.len());
    for (_, _, mut band_items) in bands {
        band_items.sort_by(|a, b| a.x.total_cmp(&b.x));
        let line = band_items
            .into_iter()
            .map(|o| o.text.trim())
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines
}

pub fn join_lines_with_dehyphenation(lines: &[String]) -> String {
    let mut out = String::new();
    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if out.is_empty() {
            out.push_str(trimmed);
            continue;
        }
        let ends_soft_hyphen = out.ends_with('-')
            && out
                .chars()
                .rev()
                .nth(1)
                .is_some_and(|ch| ch.is_ascii_alphabetic());
        let starts_lower = trimmed
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_lowercase());
        if ends_soft_hyphen && starts_lower {
            out.pop();
            out.push_str(trimmed);
        } else {
            out.push(' ');
            out.push_str(trimmed);
        }
    }
    out
}

pub fn capture_interactive_ocr() -> Result<OcrCaptureOutcome, OcrError> {
    if !preflight_screen_recording_permission() {
        let _ = request_screen_recording_permission();
        return Ok(OcrCaptureOutcome::PermissionRequired {
            message: "需要在「系统设置 → 隐私与安全性 → 录屏与系统录音」中授权 Grammatical Analysis，授权后请重启应用。".into(),
        });
    }

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path = std::env::temp_dir().join(format!("ga-ocr-{ts}.png"));
    let _cleanup = TempFileGuard(tmp_path.clone());

    let output = std::process::Command::new("/usr/sbin/screencapture")
        .arg("-i")
        .arg("-x")
        .arg(&tmp_path)
        .output()
        .map_err(|e| OcrError::CaptureFailed(format!("failed to invoke screencapture: {e}")))?;

    if !output.status.success() {
        return Err(OcrError::CaptureFailed(format!(
            "screencapture exited with {}",
            output.status
        )));
    }

    if !tmp_path.exists() || fs::metadata(&tmp_path).map(|m| m.len() == 0).unwrap_or(true) {
        return Ok(OcrCaptureOutcome::Cancelled);
    }

    let started = Instant::now();
    let text = recognize_text_from_image(&tmp_path)?;
    let latency_ms = started.elapsed().as_millis() as u64;
    if text.trim().is_empty() {
        return Ok(OcrCaptureOutcome::Cancelled);
    }

    Ok(OcrCaptureOutcome::Recognized { text, latency_ms })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn char_error_rate(expected: &str, actual: &str) -> f64 {
        let a: Vec<char> = expected.split_whitespace().collect::<Vec<_>>().join(" ").chars().collect();
        let b: Vec<char> = actual.split_whitespace().collect::<Vec<_>>().join(" ").chars().collect();
        if a.is_empty() {
            return 0.0;
        }
        let m = a.len();
        let n = b.len();
        let mut prev: Vec<usize> = (0..=n).collect();
        let mut curr = vec![0usize; n + 1];
        for i in 1..=m {
            curr[0] = i;
            for j in 1..=n {
                let cost = usize::from(a[i - 1] != b[j - 1]);
                curr[j] = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
            }
            std::mem::swap(&mut prev, &mut curr);
        }
        prev[n] as f64 / m as f64
    }

    #[test]
    fn reconstructs_two_column_reading_order_and_dehyphenates_line_wraps() {
        let obs = vec![
            OcrObservation { text: "The longitudinal anal-".into(), x: 0.05, y: 0.80, w: 0.38, h: 0.04 },
            OcrObservation { text: "ysis revealed clear gains.".into(), x: 0.05, y: 0.72, w: 0.38, h: 0.04 },
            OcrObservation { text: "Second column starts here.".into(), x: 0.55, y: 0.80, w: 0.38, h: 0.04 },
            OcrObservation { text: "And continues cleanly.".into(), x: 0.55, y: 0.72, w: 0.38, h: 0.04 },
        ];
        let text = reconstruct_reading_order(&obs);
        assert_eq!(
            text,
            "The longitudinal analysis revealed clear gains. Second column starts here. And continues cleanly."
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "20-screenshot Apple Vision OCR benchmark (requires unsandboxed Vision XPC); run with -- --ignored"]
    fn benchmark_20_real_vision_ocr_screenshots_meets_cer_and_latency() {
        use std::ffi::CString;

        let dir = std::env::temp_dir().join(format!(
            "ga-ocr-bench20-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();

        let cases: Vec<(&str, Option<&str>, bool)> = vec![
            ("The longitudinal study demonstrated that early phonetic intervention significantly improves reading fluency.", None, false),
            ("Although preliminary findings appear promising, replication across diverse cohorts remains indispensable.", None, false),
            ("Central bank officials signaled Thursday that interest rates will remain elevated through the third quarter.", None, true),
            ("Regulators opened an antitrust inquiry into whether the merger would stifle competition in cloud computing.", None, true),
            ("Not only did the catalyst accelerate reaction kinetics, but it also suppressed unwanted side products.", None, false),
            ("By decomposing variance into within-subject and between-subject components, we isolate the treatment effect.", None, false),
            ("The manuscript, which reviewers initially deemed speculative, was accepted after minor revisions.", None, true),
            ("Under conditions of extreme thermal stress, the alloy undergoes a reversible martensitic phase transition.", None, false),
            ("Comparing the two cohorts reveals a modest yet statistically robust divergence in long-term retention.", None, true),
            ("The theorem establishes a lower bound on sample complexity that no polynomial-time learner can surpass.", None, false),
            ("Absent transparent auditing standards, proprietary scoring systems risk entrenching historical disparities.", None, true),
            ("Lawmakers reached a bipartisan compromise late Tuesday, averting a partial government shutdown.", None, false),
            ("Residents across three coastal counties were urged to evacuate ahead of the approaching tropical storm.", None, true),
            ("The lantern flickered once against the salt-stained glass before surrendering to the harbor wind.", None, false),
            ("Beyond the orchard wall, where the rusted gate hung half off its hinges, wild fennel grew waist-high.", None, true),
            ("Left column paragraph introduces the methodology and baseline measurements.", Some("Right column paragraph summarizes the observed gains and error bounds."), false),
            ("First column explains how structured schemas constrain token decoding.", Some("Second column reports parse failure rates across three language models."), true),
            ("Academic papers often split dense prose across two parallel columns.", Some("Geometric bounding-box sorting preserves exact reading order offline."), false),
            ("Dark mode presentation slides require strong foreground contrast.", Some("Apple Vision handles both light and dark themes accurately."), true),
            ("Offline OCR lets readers analyze scanned paragraphs and slide decks instantly.", None, false),
        ];

        assert_eq!(cases.len(), 20);
        let mut latencies_ms = Vec::with_capacity(20);
        let mut total_cer = 0.0f64;

        for (idx, (left, right, dark_mode)) in cases.iter().enumerate() {
            let png_path = dir.join(format!("case_{idx:02}.png"));
            let c_path = CString::new(png_path.to_string_lossy().as_ref()).unwrap();
            let c_left = CString::new(*left).unwrap();
            let c_right = CString::new(right.unwrap_or("")).unwrap();
            let rendered = unsafe {
                ga_ocr_render_benchmark_png(
                    c_path.as_ptr(),
                    c_left.as_ptr(),
                    c_right.as_ptr(),
                    1400,
                    600,
                    *dark_mode,
                )
            };
            assert!(rendered, "failed to render benchmark png {idx}");

            let started = Instant::now();
            let recognized = recognize_text_from_image(&png_path).unwrap();
            let elapsed_ms = started.elapsed().as_millis() as u64;
            latencies_ms.push(elapsed_ms);

            let expected = match right {
                Some(r) => format!("{left} {r}"),
                None => (*left).to_string(),
            };
            let cer = char_error_rate(&expected, &recognized);
            total_cer += cer;
        }

        latencies_ms.sort_unstable();
        let p95_ms = latencies_ms[18];
        let avg_cer = total_cer / cases.len() as f64;
        let accuracy_pct = (1.0 - avg_cer) * 100.0;
        assert!(
            avg_cer <= 0.02,
            "Vision OCR average CER {avg_cer:.4} exceeded 2% (accuracy {accuracy_pct:.2}%)"
        );
        assert!(
            p95_ms < 1500,
            "Vision OCR p95 latency {p95_ms}ms exceeded 1500ms"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
