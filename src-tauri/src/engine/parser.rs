use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::OnceLock;

/// Windows STATUS_ACCESS_VIOLATION (`0xC0000005` as signed `i32`).
/// Video2X 6.4.0 emits this on Vulkan/ncnn DLL teardown *after* flushing and closing
/// a 100% valid output file.
pub const VIDEO2X_TEARDOWN_ACCESS_VIOLATION: i32 = -1073741819;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Video2xProgress {
    pub current_frame: u64,
    pub total_frames: u64,
    pub percent: f64,
    pub fps: Option<f64>,
    pub elapsed: Option<String>,
    pub remaining: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Video2xEvent {
    Progress(Video2xProgress),
    SuccessBanner,
    ErrorLine(String),
    LogLine(String),
}

fn ansi_csi_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]").expect("valid ANSI regex"))
}

fn video2x_progress_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"frame=(\d+)/(\d+)\s+\(([0-9.,]+)%\);\s*fps=([^;]+)(?:;\s*elapsed=(\d+:\d+:\d+);\s*remaining=(\d+:\d+:\d+))?",
        )
        .expect("valid video2x progress regex")
    })
}

fn upscayl_progress_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\s*(\d+[.,]\d+)%?\s*$").expect("valid upscayl regex"))
}

pub fn strip_ansi(input: &str) -> String {
    ansi_csi_regex().replace_all(input, "").into_owned()
}

pub fn parse_locale_f64(raw: &str) -> Option<f64> {
    let cleaned = raw.trim().replace(',', ".");
    if cleaned.is_empty() {
        return None;
    }
    let lower = cleaned.to_ascii_lowercase();
    if lower.contains("nan") || lower.contains("inf") || lower.contains("ind") {
        return None;
    }
    let val = cleaned.parse::<f64>().ok()?;
    if val.is_finite() {
        Some(val)
    } else {
        None
    }
}

/// Stateful raw-byte stream parser for Video2X stdout.
///
/// Video2X writes live progress updates using `\r\x1b[K` with NO trailing `\n`,
/// so `BufReader::read_line` would block until process exit. Feed arbitrary byte
/// chunks to `push_bytes` and receive events immediately as `\r` or `\n` arrives.
#[derive(Debug, Default)]
pub struct Video2xStreamParser {
    buf: Vec<u8>,
    pub saw_success_banner: bool,
    pub last_progress: Option<Video2xProgress>,
    pub error_lines: Vec<String>,
}

impl Video2xStreamParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_bytes(&mut self, chunk: &[u8]) -> Vec<Video2xEvent> {
        let mut events = Vec::new();
        for &b in chunk {
            if b == b'\r' || b == b'\n' {
                if !self.buf.is_empty() {
                    let raw = String::from_utf8_lossy(&self.buf).into_owned();
                    self.buf.clear();
                    if let Some(ev) = self.parse_segment(&raw) {
                        events.push(ev);
                    }
                }
            } else {
                self.buf.push(b);
            }
        }
        events
    }

    /// Flush any remaining buffered bytes at EOF.
    pub fn finish(&mut self) -> Vec<Video2xEvent> {
        if self.buf.is_empty() {
            return Vec::new();
        }
        let raw = String::from_utf8_lossy(&self.buf).into_owned();
        self.buf.clear();
        self.parse_segment(&raw).into_iter().collect()
    }

    fn parse_segment(&mut self, raw: &str) -> Option<Video2xEvent> {
        let cleaned = strip_ansi(raw);
        let line = cleaned.trim();
        if line.is_empty() {
            return None;
        }

        if let Some(caps) = video2x_progress_regex().captures(line) {
            let current_frame = caps[1].parse::<u64>().unwrap_or(0);
            let total_frames = caps[2].parse::<u64>().unwrap_or(0);
            let percent = parse_locale_f64(&caps[3]).unwrap_or(0.0).clamp(0.0, 100.0);
            let fps = parse_locale_f64(&caps[4]).filter(|&f| f > 0.0);
            let elapsed = caps.get(5).map(|m| m.as_str().to_string());
            let remaining = caps.get(6).map(|m| m.as_str().to_string());
            let progress = Video2xProgress {
                current_frame,
                total_frames,
                percent,
                fps,
                elapsed,
                remaining,
            };
            self.last_progress = Some(progress.clone());
            return Some(Video2xEvent::Progress(progress));
        }

        if line.contains("[info] Video processed successfully") {
            self.saw_success_banner = true;
            return Some(Video2xEvent::SuccessBanner);
        }

        if line.contains("[error]") || line.contains("[critical]") {
            self.error_lines.push(line.to_string());
            return Some(Video2xEvent::ErrorLine(line.to_string()));
        }

        Some(Video2xEvent::LogLine(line.to_string()))
    }
}

/// Evaluate whether a Video2X 6.4.0 run succeeded, properly handling the known
/// `0xC0000005` (`-1073741819`) Vulkan/ncnn DLL teardown exit code.
pub fn is_video2x_exit_acceptable(
    exit_code: Option<i32>,
    saw_success_banner: bool,
    output_path: &Path,
) -> bool {
    let file_ok = std::fs::metadata(output_path)
        .map(|m| m.is_file() && m.len() > 0)
        .unwrap_or(false);
    if !file_ok {
        return false;
    }
    match exit_code {
        Some(0) => true,
        Some(code) if code == VIDEO2X_TEARDOWN_ACCESS_VIOLATION => saw_success_banner,
        _ => false,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum UpscaylEvent {
    Progress(f64),
    SuccessBanner,
}

/// Parse a single stderr line from `upscayl-bin`.
/// Handles Turkish/European comma decimals (`0,00%`, `96,43%`) as well as the
/// hardcoded final `100.00` without `%`, and the `Upscayled Successfully!` banner.
pub fn parse_upscayl_line(line: &str) -> Option<UpscaylEvent> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains("Upscayled Successfully") {
        return Some(UpscaylEvent::SuccessBanner);
    }
    if let Some(caps) = upscayl_progress_regex().captures(trimmed) {
        if let Some(pct) = parse_locale_f64(&caps[1]) {
            return Some(UpscaylEvent::Progress(pct.clamp(0.0, 100.0)));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn video2x_parser_handles_cr_ansi_nan_fps_and_success_banner() {
        let mut parser = Video2xStreamParser::new();
        let stream = concat!(
            "[2026-12-15 22:49:17] [info] Video2X version 6.4.0\r\r\n",
            "\r\x1b[Kframe=0/300 (0.00%); fps=-nan(ind); elapsed=00:00:00; remaining=00:00:00",
            "\r\x1b[Kframe=5/300 (1,67%); fps=1,02; elapsed=00:00:05; remaining=00:04:55",
            "\r\x1b[Kframe=150/300 (50.00%); fps=0.99; elapsed=00:02:31; remaining=00:02:31\r\n",
            "[2026-12-15 22:54:23] [info] Video processed successfully\r\r\n"
        );

        // Feed in small irregular chunks to verify streaming boundary handling
        let mut events = Vec::new();
        for chunk in stream.as_bytes().chunks(13) {
            events.extend(parser.push_bytes(chunk));
        }
        events.extend(parser.finish());

        assert!(parser.saw_success_banner);

        let progresses: Vec<Video2xProgress> = events
            .iter()
            .filter_map(|e| match e {
                Video2xEvent::Progress(p) => Some(p.clone()),
                _ => None,
            })
            .collect();

        assert_eq!(progresses.len(), 3);
        assert_eq!(progresses[0].current_frame, 0);
        assert_eq!(progresses[0].total_frames, 300);
        assert_eq!(progresses[0].fps, None); // -nan(ind) safely ignored

        assert_eq!(progresses[1].current_frame, 5);
        assert!((progresses[1].percent - 1.67).abs() < 1e-6);
        assert!((progresses[1].fps.unwrap() - 1.02).abs() < 1e-6);

        assert_eq!(progresses[2].current_frame, 150);
        assert!((progresses[2].percent - 50.0).abs() < 1e-6);
    }

    #[test]
    fn upscayl_parser_handles_tr_commas_and_dot_100() {
        assert_eq!(parse_upscayl_line("0,00%"), Some(UpscaylEvent::Progress(0.0)));
        assert_eq!(
            parse_upscayl_line("  96,43% \r"),
            Some(UpscaylEvent::Progress(96.43))
        );
        assert_eq!(
            parse_upscayl_line("100.00"),
            Some(UpscaylEvent::Progress(100.0))
        );
        assert_eq!(
            parse_upscayl_line("🙌 Upscayled Successfully!"),
            Some(UpscaylEvent::SuccessBanner)
        );
        assert_eq!(
            parse_upscayl_line("[0 NVIDIA GeForce RTX 3060 Laptop GPU] queueC=2[8]"),
            None
        );
    }

    #[test]
    fn video2x_teardown_0xc0000005_accepted_only_with_banner_and_nonempty_output() {
        let dir = tempdir().unwrap();
        let out = dir.path().join("seg_0000.tmp.mp4");
        std::fs::write(&out, b"valid mp4 bytes").unwrap();

        // Exit 0 with valid file -> ok
        assert!(is_video2x_exit_acceptable(Some(0), false, &out));

        // 0xC0000005 WITH banner and valid file -> ok
        assert!(is_video2x_exit_acceptable(
            Some(VIDEO2X_TEARDOWN_ACCESS_VIOLATION),
            true,
            &out
        ));

        // 0xC0000005 WITHOUT banner -> rejected (real crash!)
        assert!(!is_video2x_exit_acceptable(
            Some(VIDEO2X_TEARDOWN_ACCESS_VIOLATION),
            false,
            &out
        ));

        // Different error code even with banner -> rejected
        assert!(!is_video2x_exit_acceptable(Some(1), true, &out));

        // Empty file -> rejected
        let empty = dir.path().join("empty.mp4");
        std::fs::write(&empty, b"").unwrap();
        assert!(!is_video2x_exit_acceptable(
            Some(VIDEO2X_TEARDOWN_ACCESS_VIOLATION),
            true,
            &empty
        ));
    }
}
