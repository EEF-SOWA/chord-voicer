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

/// Chords of a song analyzed by eefsowa.xyz (its tools/chords.py JSON).
#[cfg(any(target_arch = "wasm32", test))]
pub struct GaxChords {
    pub bpm: f32,
    pub bar1: f32,
    pub segments: Vec<tr::Segment>,
}

/// Reads {"bpm": f|null, "bar1": f, "segments": [[start, end, "A:min7"], ...]}; no tempo means 120 BPM from 0 s.
#[cfg(any(target_arch = "wasm32", test))]
pub fn gax_chords(json: &[u8]) -> Result<GaxChords, String> {
    let v: serde_json::Value = serde_json::from_slice(json).map_err(|e| e.to_string())?;
    let segments = v["segments"]
        .as_array()
        .ok_or("no segments")?
        .iter()
        .map(|s| {
            Some(tr::Segment {
                start: s[0].as_f64()? as f32,
                end: s[1].as_f64()? as f32,
                symbol: btc_symbol(s[2].as_str()?),
            })
        })
        .collect::<Option<Vec<_>>>()
        .ok_or("bad segment")?;
    Ok(GaxChords {
        bpm: v["bpm"].as_f64().unwrap_or(120.0) as f32,
        bar1: v["bar1"].as_f64().unwrap_or(0.0) as f32,
        segments,
    })
}

/// An analysis as the web worker sends it: JSON without the samples, plus the samples.
#[cfg(any(target_arch = "wasm32", test))]
pub fn worker_meta(result: Result<Analysis, String>) -> (String, Vec<f32>) {
    match result {
        Ok(a) => {
            let meta = serde_json::json!({"chart": a.chart, "bpm": a.bpm, "model": a.model, "segments": segments_json(&a.segments),
                "rate": a.recording.rate, "downbeat": a.recording.downbeat});
            (meta.to_string(), a.recording.samples)
        }
        Err(err) => (serde_json::json!({"error": err}).to_string(), Vec::new()),
    }
}

/// Reads worker_meta's JSON back into an Analysis.
#[cfg(any(target_arch = "wasm32", test))]
pub fn from_worker(meta: &str, samples: Vec<f32>) -> Result<Analysis, String> {
    let v: serde_json::Value = serde_json::from_str(meta).map_err(|e| e.to_string())?;
    if let Some(err) = v["error"].as_str() {
        return Err(err.into());
    }
    let segments = parse_segments(&v["segments"]).ok_or("bad segments")?;
    Ok(Analysis {
        chart: v["chart"].as_str().ok_or("no chart")?.into(),
        bpm: v["bpm"].as_f64().ok_or("no bpm")? as f32,
        model: if v["model"] == "BTC" { "BTC" } else { "DSP" },
        segments,
        recording: Recording {
            samples,
            rate: v["rate"].as_u64().ok_or("no rate")? as u32,
            downbeat: v["downbeat"].as_f64().unwrap_or(0.0) as f32,
        },
    })
}

/// Segments as [start, end, symbol] arrays.
fn segments_json(segments: &[tr::Segment]) -> serde_json::Value {
    segments
        .iter()
        .map(|s| serde_json::json!([s.start, s.end, s.symbol]))
        .collect()
}

fn parse_segments(v: &serde_json::Value) -> Option<Vec<tr::Segment>> {
    v.as_array()?
        .iter()
        .map(|s| {
            Some(tr::Segment {
                start: s[0].as_f64()? as f32,
                end: s[1].as_f64()? as f32,
                symbol: s[2].as_str()?.into(),
            })
        })
        .collect()
}

/// A project saved with its analyzed song: the project JSON plus "audio" (the file path), "bar1" and "segments".
/// Project::from_json and the plugin ignore the extra keys.
#[cfg(not(target_arch = "wasm32"))]
pub fn with_song(
    project: &chord_voicer_core::project::Project,
    audio: &std::path::Path,
    bar1: Option<f32>,
    segments: &[tr::Segment],
) -> String {
    let mut v = serde_json::to_value(project).unwrap_or_default();
    v["audio"] = audio.to_string_lossy().into();
    v["bar1"] = bar1.into();
    v["segments"] = segments_json(segments);
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

/// The song saved by with_song: audio path, bar 1 and segments; None for a plain project.
#[cfg(not(target_arch = "wasm32"))]
pub fn song_of(json: &str) -> Option<(std::path::PathBuf, Option<f32>, Vec<tr::Segment>)> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    Some((
        v["audio"].as_str()?.into(),
        v["bar1"].as_f64().map(|b| b as f32),
        parse_segments(&v["segments"]).unwrap_or_default(),
    ))
}

/// The edit saved on eefsowa.xyz: {"bar1": f|null, "project": <Project>}.
#[cfg(any(target_arch = "wasm32", test))]
pub fn gax_save_body(project: &chord_voicer_core::project::Project, bar1: Option<f32>) -> String {
    serde_json::json!({"bar1": bar1, "project": project}).to_string()
}

#[cfg(any(target_arch = "wasm32", test))]
pub fn gax_saved(
    json: &[u8],
) -> Result<(chord_voicer_core::project::Project, Option<f32>), String> {
    let v: serde_json::Value = serde_json::from_slice(json).map_err(|e| e.to_string())?;
    let mut project: chord_voicer_core::project::Project =
        serde_json::from_value(v["project"].clone()).map_err(|e| e.to_string())?;
    project.sanitize();
    Ok((project, v["bar1"].as_f64().map(|b| b as f32)))
}

/// BTC's root:quality label as a chart symbol; N and X (unknown) become N. Chart symbols ("Am7") pass through.
#[cfg(any(target_arch = "wasm32", test))]
fn btc_symbol(label: &str) -> String {
    let (root, quality) = label.split_once(':').unwrap_or((label, "maj"));
    let suffix = match quality {
        "maj" => "",
        "min" => "m",
        "min6" => "m6",
        "maj6" => "6",
        "min7" => "m7",
        "minmaj7" => "mMaj7",
        "hdim7" => "m7b5",
        q @ ("dim" | "aug" | "maj7" | "7" | "dim7" | "sus2" | "sus4") => q,
        _ => return "N".into(),
    };
    if matches!(root, "N" | "X") {
        return "N".into();
    }
    format!("{root}{suffix}")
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
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("links must start with http:// or https://".into());
    }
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
        .arg("--")
        .arg(url)
        .output()
        .map_err(|e| format!("yt-dlp not found ({e}); install it to analyze page links"))?;
    if !status.status.success() {
        let err = String::from_utf8_lossy(&status.stderr);
        return Err(err.lines().last().unwrap_or("yt-dlp failed").to_string());
    }
    let bytes = std::fs::read(&out).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&dir);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn fetch_rejects_non_http_links() {
        assert!(fetch("--exec=touch /tmp/x").is_err());
        assert!(fetch("file:///etc/passwd").is_err());
    }

    #[test]
    fn reads_gax_chords() {
        let analysis = Analysis {
            chart: "| Am7 |".into(),
            bpm: 96.0,
            model: "DSP",
            segments: vec![tr::Segment {
                start: 0.5,
                end: 3.0,
                symbol: "Am7".into(),
            }],
            recording: Recording {
                samples: vec![0.25; 4],
                rate: 22050,
                downbeat: 0.5,
            },
        };
        let (meta, samples) = worker_meta(Ok(analysis));
        let back = from_worker(&meta, samples).unwrap();
        assert_eq!(
            (
                back.chart.as_str(),
                back.bpm,
                back.model,
                back.recording.rate
            ),
            ("| Am7 |", 96.0, "DSP", 22050)
        );
        assert_eq!(
            (
                back.segments[0].symbol.as_str(),
                back.recording.samples.len()
            ),
            ("Am7", 4)
        );
        let (meta, _) = worker_meta(Err("too short".into()));
        assert_eq!(
            from_worker(&meta, Vec::new()).err().as_deref(),
            Some("too short")
        );

        let mut project = chord_voicer_core::project::Project::new();
        project.tempo = 101.0;
        let (back, bar1) = gax_saved(gax_save_body(&project, Some(0.75)).as_bytes()).unwrap();
        assert_eq!((back.to_json(), bar1), (project.to_json(), Some(0.75)));
        assert!(gax_saved(br#"{"bar1": 1}"#).is_err());

        let json = br#"{"bpm": 96.0, "bar1": 0.5, "segments": [[0.0, 0.5, "N"], [0.5, 3.0, "A:min7"], [3.0, 5.5, "C#:hdim7"], [5.5, 8.0, "F"], [8.0, 9.0, "X"]]}"#;
        let song = gax_chords(json).unwrap();
        assert_eq!((song.bpm, song.bar1), (96.0, 0.5));
        let symbols: Vec<&str> = song.segments.iter().map(|s| s.symbol.as_str()).collect();
        assert_eq!(symbols, ["N", "Am7", "C#m7b5", "F", "N"]);
        assert_eq!(
            (btc_symbol("Dbm7b5"), btc_symbol("Am7"), btc_symbol("N")),
            ("Dbm7b5".into(), "Am7".into(), "N".into())
        );
        for q in [
            "maj", "min", "dim", "aug", "min6", "maj6", "min7", "minmaj7", "maj7", "7", "dim7",
            "hdim7", "sus2", "sus4",
        ] {
            let s = btc_symbol(&format!("Bb:{q}"));
            assert!(chord_voicer_core::parse(&s).is_ok(), "{q} -> {s}");
        }
        let none = gax_chords(br#"{"bpm": null, "bar1": 0, "segments": []}"#).unwrap();
        assert_eq!(none.bpm, 120.0);
        assert!(gax_chords(br#"{"segments": [[0, "x"]]}"#).is_err());
    }

    #[test]
    fn project_keeps_its_song() {
        let project = chord_voicer_core::project::Project::new();
        let segments = vec![tr::Segment {
            start: 0.5,
            end: 3.0,
            symbol: "Am7".into(),
        }];
        let json = with_song(&project, "/m/song.wav".as_ref(), Some(0.5), &segments);
        assert_eq!(
            chord_voicer_core::project::Project::from_json(&json),
            Ok(project.clone())
        );
        assert_eq!(
            song_of(&json),
            Some(("/m/song.wav".into(), Some(0.5), segments))
        );
        assert_eq!(song_of(&project.to_json()), None);
    }
}
