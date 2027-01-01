//! Model download/cache following TinyASR's INTEGRATION.md version rule:
//! for each code use the entry with the highest version <= tinyasr::version().

use serde::Deserialize;
use std::io::Read;
use std::path::PathBuf;

const MODELS_JSON: &str =
    "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models.json";

#[derive(Deserialize)]
struct Entry {
    languages: Vec<String>,
    model: String,
    version: u32,
}

pub struct Paths {
    pub asr: PathBuf,
    pub vad: PathBuf,
    pub para: PathBuf,
}

fn cache_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("iTzParsaASR").join("models")
}

fn resolve<'a>(entries: &'a [Entry], code: &str) -> Option<&'a Entry> {
    entries
        .iter()
        .filter(|e| e.version <= tinyasr::version())
        .filter(|e| e.languages.iter().any(|l| l.eq_ignore_ascii_case(code)))
        .max_by_key(|e| e.version)
}

fn download_gz(url: &str, dest: &PathBuf) -> Result<(), String> {
    if dest.exists() {
        return Ok(());
    }
    println!("downloading {} …", dest.file_name().unwrap().to_string_lossy());
    let resp = ureq::get(url).call().map_err(|e| e.to_string())?;
    let mut gz = flate2::read::GzDecoder::new(resp.into_reader());
    let tmp = dest.with_extension("tmp");
    let mut out = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    std::io::copy(&mut gz, &mut out).map_err(|e| e.to_string())?;
    drop(out);
    std::fs::rename(&tmp, dest).map_err(|e| e.to_string())
}

/// Ensure the speech model for `lang` plus silero-vad and tinypar are cached.
pub fn ensure(lang: &str) -> Result<Paths, String> {
    let dir = cache_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let asr = if lang == "tinylid" { dir.join("tinylid.bin") } else { dir.join(format!("{lang}.tzf")) };
    let vad = dir.join("silero_vad.onnx");
    let para = dir.join("tinypar.tpar");
    if asr.exists() && vad.exists() && para.exists() {
        return Ok(Paths { asr, vad, para });
    }
    let mut body = String::new();
    ureq::get(MODELS_JSON)
        .call()
        .map_err(|e| e.to_string())?
        .into_reader()
        .read_to_string(&mut body)
        .map_err(|e| e.to_string())?;
    let entries: Vec<Entry> = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    for (code, dest) in [(lang, &asr), ("silero-vad", &vad), ("tinypar", &para)] {
        let entry = resolve(&entries, code)
            .ok_or_else(|| format!("no TinyASR model entry for {code}"))?;
        download_gz(&entry.model, dest)?;
    }
    Ok(Paths { asr, vad, para })
}
