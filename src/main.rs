//! iTzParsa ASR — offline Persian & English dictation for Windows.
//!
//! Created by Parsa Aghabik Zadeh (پارسا آقابیک زاده), network engineer /
//! IT consultant — https://iparsa.in
//!
//! Speech recognition is powered by TinyASR (Telegram), Apache-2.0:
//! https://github.com/dkaraush/tinyasr — see NOTICE.md.
//!
//! Usage:
//!   itzparsa-asr              dictation, language auto-detected (fa/en)
//!   itzparsa-asr --lang fa    dictation in Persian only
//!   itzparsa-asr --lang en    dictation in English only
//!   itzparsa-asr file.wav     transcribe a WAV file (auto language)

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod gui;
mod models;
mod paste;
mod record;

use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc;

/// Make the Windows console show Persian correctly: UTF-8 code page,
/// virtual-terminal processing, and a clear window title. Without this,
/// Persian text prints as boxes/garbage in the classic console even
/// though the recognized text itself (clipboard/paste) is correct.
/// Note: the console font also needs Persian glyphs — Windows Terminal
/// (default on Windows 11) and Consolas/Cascadia handle it; the old
/// raster font does not.
fn setup_console() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Console::{
            GetConsoleMode, GetStdHandle, SetConsoleCP, SetConsoleMode, SetConsoleOutputCP,
            SetConsoleTitleW, CONSOLE_MODE, ENABLE_VIRTUAL_TERMINAL_PROCESSING, STD_OUTPUT_HANDLE,
        };
        let _ = SetConsoleOutputCP(65001);
        let _ = SetConsoleCP(65001);
        if let Ok(out) = GetStdHandle(STD_OUTPUT_HANDLE) {
            let mut mode = CONSOLE_MODE(0);
            if GetConsoleMode(out, &mut mode).is_ok() {
                let _ = SetConsoleMode(out, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
            }
        }
        let title: Vec<u16> = "iTzParsa ASR — تبدیل گفتار به متن\0".encode_utf16().collect();
        let _ = SetConsoleTitleW(windows::core::PCWSTR(title.as_ptr()));
    }
}

fn beep() {
    print!("\x07");
    let _ = std::io::stdout().flush();
}

#[derive(Clone, Copy, PartialEq)]
enum Lang {
    Auto,
    Fa,
    En,
}

fn parse_lang(args: &[String]) -> Lang {
    let mut lang = Lang::Auto;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let v = if a == "--lang" {
            it.next().map(|s| s.as_str())
        } else if let Some(v) = a.strip_prefix("--lang=") {
            Some(v)
        } else if a == "fa" || a == "en" || a == "auto" {
            Some(a.as_str())
        } else {
            None
        };
        match v {
            Some("fa") => lang = Lang::Fa,
            Some("en") => lang = Lang::En,
            Some("auto") => lang = Lang::Auto,
            _ => {}
        }
    }
    lang
}

fn main() {
    setup_console();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("iTzParsa ASR — تبدیل گفتار فارسی و انگلیسی به متن، کاملاً آفلاین");
        println!("ساخته پارسا آقابیک زاده — https://iparsa.in");
        println!();
        println!("اجرا:        itzparsa-asr            (زبان خودکار تشخیص داده می‌شه)");
        println!("فقط فارسی:   itzparsa-asr --lang fa");
        println!("فقط انگلیسی: itzparsa-asr --lang en");
        println!("فایل صوتی:   itzparsa-asr voice.wav");
        println!();
        println!("توی برنامه: Ctrl+Alt+D شروع/پایان ضبط، Ctrl+C خروج.");
        return;
    }
    let lang = parse_lang(&args);
    #[cfg(windows)]
    if !args.iter().any(|a| a == "--console" || a.ends_with(".wav")) {
        if let Err(e) = gui::run(lang) {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return;
    }
    let result = if let Some(wav) = args.iter().find(|a| a.ends_with(".wav")) {
        transcribe_wav(&PathBuf::from(wav), lang).map(|text| println!("{text}"))
    } else {
        dictation(lang)
    };
    if let Err(e) = result {
        eprintln!("خطا / Error: {e}");
        eprintln!("اگه بار اوله، اینترنت رو چک کن تا مدل دانلود بشه؛ بعدش آفلاین کار می‌کنه.");
        std::process::exit(1);
    }
}

/// Loaded recognizers. In auto mode both languages plus tinylid are
/// loaded and each utterance is routed to the right model — speaking
/// English into the Persian model (or the reverse) is the main source
/// of garbage output, so this matters more than any decoding tweak.
struct Engine {
    fa: Option<tinyasr::Models>,
    en: Option<tinyasr::Models>,
    lid: Option<tinyasr::lid::Model>,
}

fn load_one(lang: &str) -> Result<tinyasr::Models, String> {
    let paths = models::ensure(lang)?;
    let mut m = tinyasr::Models::load_file(&paths.asr, &paths.vad)
        .map_err(|e| format!("model load failed: {e}"))?;
    if let Ok(para) = std::fs::read(&paths.para) {
        let _ = m.set_para(Some(&para));
    }
    m.set_threads(std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4));
    Ok(m)
}

fn load_engine(lang: Lang) -> Result<Engine, String> {
    let fa = if lang != Lang::En { Some(load_one("fa")?) } else { None };
    let en = if lang != Lang::Fa { Some(load_one("en")?) } else { None };
    let lid = if lang == Lang::Auto {
        let paths = models::ensure("tinylid")?;
        let bytes = std::fs::read(&paths.asr).map_err(|e| e.to_string())?;
        let mut lid = tinyasr::lid::Model::from_bytes(&bytes).map_err(|e| e.to_string())?;
        if let Ok(vad) = std::fs::read(&paths.vad) {
            let _ = lid.set_vad(&vad);
        }
        Some(lid)
    } else {
        None
    };
    Ok(Engine { fa, en, lid })
}

impl Engine {
    /// Pick the language for this utterance; returns (code, confidence).
    fn pick(&self, pcm: &[f32]) -> (&'static str, Option<f32>) {
        match (&self.fa, &self.en, &self.lid) {
            (Some(_), None, _) => ("fa", None),
            (None, Some(_), _) => ("en", None),
            (_, _, Some(lid)) => match lid.detect(pcm, &["fa", "en"]) {
                Some((code, p)) if code == "en" => ("en", Some(p)),
                Some((_, p)) => ("fa", Some(p)),
                None => ("fa", None),
            },
            _ => ("fa", None),
        }
    }

    fn recognize(&self, pcm: &[f32]) -> Result<(String, &'static str, Option<f32>), String> {
        let (code, conf) = self.pick(pcm);
        let models = if code == "en" { self.en.as_ref() } else { self.fa.as_ref() }
            .ok_or("model not loaded")?;
        // Full-context transcription of the finished recording (not the
        // streaming session): better accuracy for dictation, beam 8.
        let mut tr = tinyasr::Transcription::new(models, code, 8)
            .map_err(|e| format!("session failed: {e}"))?;
        tr.push(pcm);
        tr.finish();
        let mut text = String::new();
        for words in tr {
            for w in &words {
                if !text.is_empty() && !w.join {
                    text.push(' ');
                }
                text.push_str(&w.text);
            }
        }
        Ok((text.trim().to_string(), code, conf))
    }
}


impl Engine {
    /// Streaming dictation: recognize while recording. Buffers the first
    /// ~1.6 s to detect the language, then feeds a TinyASR Session chunk
    /// by chunk; committed segments are handed to `on_commit` as soon as
    /// they are final (type-as-you-speak), partials to `on_partial`.
    pub fn stream(
        &self,
        rx: std::sync::mpsc::Receiver<Vec<f32>>,
        stop: &std::sync::atomic::AtomicBool,
        mut on_commit: impl FnMut(&str),
        mut on_partial: impl FnMut(&str),
    ) -> Result<(String, &'static str), String> {
        use std::sync::atomic::Ordering;
        let mut buffered: Vec<f32> = Vec::new();
        while buffered.len() < 25_600 && !stop.load(Ordering::Relaxed) {
            match rx.recv_timeout(std::time::Duration::from_millis(200)) {
                Ok(chunk) => buffered.extend(chunk),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
        }
        // Drain anything already queued.
        while let Ok(chunk) = rx.try_recv() {
            buffered.extend(chunk);
        }
        let mut probe = buffered.clone();
        normalize(&mut probe);
        let (code, _conf) = self.pick(&probe);
        let models = if code == "en" { self.en.as_ref() } else { self.fa.as_ref() }
            .ok_or("model not loaded")?;
        let opt = tinyasr::Options { beam: 4, ..Default::default() };
        let mut session = tinyasr::Session::new(models, code, opt)
            .map_err(|e| format!("session failed: {e}"))?;
        let mut full = String::new();
        let mut handle = |events: Vec<tinyasr::Event>, full: &mut String,
                          on_commit: &mut dyn FnMut(&str), on_partial: &mut dyn FnMut(&str)| {
            for ev in events {
                match ev {
                    tinyasr::Event::Commit(words) => {
                        let mut seg = String::new();
                        for w in &words {
                            if !seg.is_empty() && !w.join { seg.push(' '); }
                            seg.push_str(&w.text);
                        }
                        let seg = seg.trim().to_string();
                        if !seg.is_empty() {
                            if !full.is_empty() { full.push(' '); }
                            full.push_str(&seg);
                            on_commit(&seg);
                        }
                    }
                    tinyasr::Event::Partial { open, tail } => {
                        let mut t = String::new();
                        for w in open.iter().chain(tail.iter()) {
                            if !t.is_empty() && !w.join { t.push(' '); }
                            t.push_str(&w.text);
                        }
                        if !t.trim().is_empty() { on_partial(t.trim()); }
                    }
                    tinyasr::Event::Replace(words) => {
                        let mut t = String::new();
                        for w in &words {
                            if !t.is_empty() && !w.join { t.push(' '); }
                            t.push_str(&w.text);
                        }
                        *full = t.trim().to_string();
                    }
                    _ => {}
                }
            }
        };
        let ev = session.push(&probe);
        handle(ev, &mut full, &mut on_commit, &mut on_partial);
        loop {
            match rx.recv_timeout(std::time::Duration::from_millis(150)) {
                Ok(mut chunk) => {
                    normalize(&mut chunk);
                    let ev = session.push(&chunk);
                    handle(ev, &mut full, &mut on_commit, &mut on_partial);
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if stop.load(Ordering::Relaxed) { break; }
                }
                Err(_) => break,
            }
            if stop.load(Ordering::Relaxed) {
                while let Ok(mut chunk) = rx.try_recv() {
                    normalize(&mut chunk);
                    let ev = session.push(&chunk);
                    handle(ev, &mut full, &mut on_commit, &mut on_partial);
                }
                break;
            }
        }
        let ev = session.finish();
        handle(ev, &mut full, &mut on_commit, &mut on_partial);
        Ok((full.trim().to_string(), code))
    }
}

/// Normalize quiet recordings up (mic far away) and report the peak so
/// the user can be told when the mic is too quiet or clipping.
fn normalize(pcm: &mut [f32]) -> f32 {
    let peak = pcm.iter().fold(0f32, |a, &s| a.max(s.abs()));
    if peak > 0.001 && peak < 0.5 {
        let gain = (0.9 / peak).min(12.0);
        for s in pcm.iter_mut() {
            *s = (*s * gain).clamp(-1.0, 1.0);
        }
    }
    peak
}

fn transcribe_wav(path: &PathBuf, lang: Lang) -> Result<String, String> {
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
    let mut mono = record::to_mono_16k(&raw, spec.channels as usize, spec.sample_rate);
    normalize(&mut mono);
    let engine = load_engine(lang)?;
    Ok(engine.recognize(&mono)?.0)
}

fn dictation(lang: Lang) -> Result<(), String> {
    println!("══════════════════════════════════════════════════");
    println!("  iTzParsa ASR — تبدیل گفتار به متن (آفلاین)");
    println!("  ساخته پارسا آقابیک زاده — iparsa.in");
    println!("══════════════════════════════════════════════════");
    println!("در حال آماده‌سازی مدل‌ها… (فقط بار اول دانلود می‌شن)");
    let engine = load_engine(lang)?;
    println!();
    println!("✅ آماده‌ست!");
    println!("   ۱. هر جا می‌خوای متن نوشته بشه کلیک کن (ورد، تلگرام، مرورگر…)");
    println!("   ۲. Ctrl+Alt+D رو بزن و حرف بزن (فارسی یا انگلیسی، خودش تشخیص می‌ده)");
    println!("   ۳. دوباره Ctrl+Alt+D رو بزن؛ متن همون‌جا نوشته می‌شه");
    println!("   خروج: Ctrl+C");
    println!();
    println!("Ready. Ctrl+Alt+D start/stop dictation, Ctrl+C quit.");
    println!("──────────────────────────────────────────────────");

    let (tx, rx) = mpsc::channel::<()>();
    paste::spawn_hotkey(tx)?;
    let engine = std::sync::Arc::new(engine);
    let mut active: Option<(record::Recording, std::sync::Arc<std::sync::atomic::AtomicBool>, std::thread::JoinHandle<()>)> = None;
    for () in rx {
        match active.take() {
            None => match record::start_streaming() {
                Ok((rec, chunks)) => {
                    beep();
                    println!("🔴 در حال ضبط… حرف بزن، متن همزمان نوشته می‌شه؛ پایان: Ctrl+Alt+D");
                    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                    let stop2 = std::sync::Arc::clone(&stop);
                    let eng = std::sync::Arc::clone(&engine);
                    let handle = std::thread::spawn(move || {
                        let mut first = true;
                        let out = eng.stream(chunks, &stop2,
                            |seg| {
                                println!("✅ {seg}");
                                let text = if first { seg.to_string() } else { format!(" {seg}") };
                                first = false;
                                let _ = paste::paste_at_cursor(&text);
                            },
                            |partial| {
                                print!("\r🎙 {partial}   ");
                                let _ = std::io::stdout().flush();
                            });
                        match out {
                            Ok((full, _)) if !full.is_empty() => println!("\nمتن کامل: {full}"),
                            Ok(_) => println!("\n(چیزی تشخیص داده نشد)"),
                            Err(e) => println!("\n⚠️ خطا: {e}"),
                        }
                    });
                    active = Some((rec, stop, handle));
                }
                Err(e) => println!("⚠️ میکروفون باز نشد: {e}"),
            },
            Some((rec, stop, handle)) => {
                drop(rec);
                stop.store(true, std::sync::atomic::Ordering::Relaxed);
                beep();
                let _ = handle.join();
                println!("──────────────────────────────────────────────────");
            }
        }
    }
    Ok(())
}
