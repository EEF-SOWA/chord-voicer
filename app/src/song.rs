//! Song analysis: audio bytes or a link -> chord chart text and tempo.
use chord_voicer_transcribe as tr;

pub const AUDIO_EXTS: &[&str] = &["wav", "mp3", "flac", "m4a", "aac", "mp4", "ogg"];

pub struct Analysis {
    pub chart: String,
    pub bpm: f32,
    pub model: &'static str,
    /// Raw chord segments, kept so the chart can be re-split at a corrected tempo and downbeat.
    pub segments: Vec<tr::Segment>,
    pub recording: Recording,
}

pub struct Recording {
    pub samples: Vec<f32>,
    pub rate: u32,
    pub downbeat: f32,
}

pub fn analyze(bytes: &[u8], ext: Option<&str>) -> Result<Analysis, String> {
    let (samples, sr) = tr::decode(bytes, ext)?;
    if samples.len() < sr as usize * 2 {
        return Err("audio is shorter than 2 seconds".into());
    }
    let (bpm, offset) = tr::estimate_beats(&samples, sr);
    let (segs, model) = segments(&samples, sr)?;
    let chart = tr::to_chart(&segs, bpm, offset);
    if chart.trim().is_empty() {
        return Err("no chords found".into());
    }
    Ok(Analysis {
        chart,
        bpm,
        model,
        segments: segs,
        recording: Recording {
            samples,
            rate: sr,
            downbeat: offset,
        },
    })
}

/// BTC model when its weights are installed, else the DSP analyzer.
#[cfg(not(target_arch = "wasm32"))]
fn segments(samples: &[f32], sr: u32) -> Result<(Vec<tr::Segment>, &'static str), String> {
    match btc_weights() {
        Some(w) => Ok((tr::analyze_btc(samples, sr, &w)?, "BTC")),
        None => Ok((tr::analyze(samples, sr), "DSP")),
    }
}

#[cfg(target_arch = "wasm32")]
fn segments(samples: &[f32], sr: u32) -> Result<(Vec<tr::Segment>, &'static str), String> {
    Ok((tr::analyze(samples, sr), "DSP"))
}

/// Weights from the app bundle's Resources, $CHORD_VOICER_BTC, or the dev build dir.
#[cfg(not(target_arch = "wasm32"))]
fn btc_weights() -> Option<Vec<u8>> {
    const NAME: &str = "btc_large_voca.safetensors";
    let exe = std::env::current_exe().ok();
    let bundled = exe
        .as_ref()
        .and_then(|e| e.parent())
        .map(|d| d.join("../Resources").join(NAME));
    let dev = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../target/btc")
        .join(NAME);
    bundled
        .into_iter()
        .chain(std::env::var_os("CHORD_VOICER_BTC").map(Into::into))
        .chain([dev])
        .find_map(|p| std::fs::read(p).ok())
}

/// Audio bytes behind a link: direct audio files are fetched here, other pages (YouTube ...) go through yt-dlp.
#[cfg(not(target_arch = "wasm32"))]
pub fn fetch(url: &str) -> Result<(Vec<u8>, Option<String>), String> {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    if let Some(ext) = ext.filter(|e| AUDIO_EXTS.contains(&e.as_str())) {
        let bytes = ureq::get(url)
            .call()
            .map_err(|e| e.to_string())?
            .body_mut()
            .with_config()
            .limit(200 << 20)
            .read_to_vec()
            .map_err(|e| e.to_string())?;
        return Ok((bytes, Some(ext)));
    }
    let dir = std::env::temp_dir().join(format!("chord-voicer-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = dir.join("song.mp3");
    let _ = std::fs::remove_file(&out);
    // shortcut: needs yt-dlp and ffmpeg on PATH, replace with a Rust downloader if one becomes reliable.
    let status = std::process::Command::new(yt_dlp())
        // ffmpeg for the mp3 conversion; Finder-launched apps lack Homebrew's PATH.
        .env(
            "PATH",
            format!(
                "/opt/homebrew/bin:/usr/local/bin:{}",
                std::env::var("PATH").unwrap_or_default()
            ),
        )
        .args(["--no-playlist", "-x", "--audio-format", "mp3", "-o"])
        .arg(dir.join("song.%(ext)s"))
        .arg(url)
        .output()
        .map_err(|e| format!("yt-dlp not found ({e}); install it to analyze page links"))?;
    if !status.status.success() {
        let err = String::from_utf8_lossy(&status.stderr);
        return Err(err.lines().last().unwrap_or("yt-dlp failed").to_string());
    }
    let bytes = std::fs::read(&out).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&out);
    Ok((bytes, Some("mp3".into())))
}

/// Apps started from Finder get a minimal PATH, so look in the usual install places too.
#[cfg(not(target_arch = "wasm32"))]
fn yt_dlp() -> std::path::PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    [
        format!("{home}/.local/bin/yt-dlp"),
        "/opt/homebrew/bin/yt-dlp".into(),
        "/usr/local/bin/yt-dlp".into(),
    ]
    .into_iter()
    .map(std::path::PathBuf::from)
    .find(|p| p.exists())
    .unwrap_or_else(|| "yt-dlp".into())
}
