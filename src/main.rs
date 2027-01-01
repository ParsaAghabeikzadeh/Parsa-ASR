//! iTzParsa ASR — offline Persian & English dictation for Windows.
//!
//! Created by Parsa Aghabik Zadeh (پارسا آقابیک زاده), network engineer /
//! IT consultant — https://iparsa.in
//!
//! Speech recognition is powered by TinyASR (Telegram), Apache-2.0:
//! https://github.com/dkaraush/tinyasr — see NOTICE.md.
//!
//! Usage:
//!   itzparsa-asr                 dictation mode: Ctrl+Alt+D toggles recording,
//!                             recognized text is pasted at the cursor
//!   itzparsa-asr --lang en       dictation in English (default: fa)
//!   itzparsa-asr file.wav [fa]   transcribe a WAV file to stdout

mod models;
mod paste;
mod record;

use std::path::PathBuf;
use std::sync::mpsc;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(first) = args.first() {
        if first.ends_with(".wav") {
            let lang = args.get(1).map(|s| s.as_str()).unwrap_or("fa");
            match transcribe_wav(&PathBuf::from(first), lang) {
                Ok(text) => println!("{text}"),
                Err(e) => {
                    eprintln!("error: {e}");
                    std::process::exit(1);
                }
            }
            return;
        }
    }
    let lang = if args.iter().any(|a| a == "en" || a == "--lang=en") {
        "en"
    } else {
        "fa"
    };
    if let Err(e) = dictation(lang) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

/// Load (downloading on first run) the TinyASR model for `lang`.
fn load_models(lang: &str) -> Result<tinyasr::Models, String> {
    let paths = models::ensure(lang)?;
    let mut m = tinyasr::Models::load_file(&paths.asr, &paths.vad)
        .map_err(|e| format!("model load failed: {e}"))?;
    if let Ok(para) = std::fs::read(&paths.para) {
        let _ = m.set_para(Some(&para));
    }
    m.set_threads(4);
    Ok(m)
}

/// Recognize mono 16 kHz f32 audio in one language; returns plain text.
fn recognize(models: &tinyasr::Models, lang: &str, pcm: &[f32]) -> Result<String, String> {
    let mut session = tinyasr::Session::new(models, lang, Default::default())
        .map_err(|e| format!("session failed: {e}"))?;
    let mut words: Vec<tinyasr::Word> = Vec::new();
    for event in session.push(pcm).into_iter().chain(session.finish()) {
        match event {
            tinyasr::Event::Commit(w) => words.extend(w),
            tinyasr::Event::Replace(w) => words = w,
            _ => {}
        }
    }
    let mut text = String::new();
    for w in &words {
        if !text.is_empty() && !w.join {
            text.push(' ');
        }
        text.push_str(&w.text);
    }
    Ok(text.trim().to_string())
}

fn transcribe_wav(path: &PathBuf, lang: &str) -> Result<String, String> {
    let mut reader = hound::WavReader::open(path).map_err(|e| e.to_string())?;
    let spec = reader.spec();
    let raw: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())?,
        hound::SampleFormat::Int => {
            let max = (1i64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 / max))
                .collect::<Result<_, _>>()
                .map_err(|e| e.to_string())?
        }
    };
    let mono = record::to_mono_16k(&raw, spec.channels as usize, spec.sample_rate);
    let models = load_models(lang)?;
    recognize(&models, lang, &mono)
}

fn dictation(lang: &str) -> Result<(), String> {
    println!("iTzParsa ASR — loading {lang} model (first run downloads it)…");
    let models = load_models(lang)?;
    println!("Ready. Press Ctrl+Alt+D to start/stop dictation. Ctrl+C to quit.");

    let (tx, rx) = mpsc::channel::<()>();
    paste::spawn_hotkey(tx)?;

    let mut recording: Option<record::Recording> = None;
    for () in rx {
        match recording.take() {
            None => {
                recording = Some(record::start()?);
                println!("● recording… press Ctrl+Alt+D to stop");
            }
            Some(rec) => {
                let pcm = rec.stop();
                println!("… recognizing {} s of audio", pcm.len() / 16_000);
                let text = recognize(&models, lang, &pcm)?;
                if text.is_empty() {
                    println!("(no speech recognized)");
                } else {
                    println!("{text}");
                    paste::paste_at_cursor(&text)?;
                }
            }
        }
    }
    Ok(())
}
