//! Microphone capture (cpal) → mono 16 kHz f32 for TinyASR.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::{Arc, Mutex};

pub struct Recording {
    stream: cpal::Stream,
    buf: Arc<Mutex<Vec<f32>>>,
    channels: usize,
    sample_rate: u32,
}

pub fn start() -> Result<Recording, String> {
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or("no microphone found")?;
    let config = device
        .default_input_config()
        .map_err(|e| e.to_string())?;
    let channels = config.channels() as usize;
    let sample_rate = config.sample_rate().0;
    let buf = Arc::new(Mutex::new(Vec::<f32>::new()));
    let sink = Arc::clone(&buf);
    let stream = device
        .build_input_stream(
            &config.into(),
            move |data: &[f32], _| {
                if let Ok(mut b) = sink.lock() {
                    b.extend_from_slice(data);
                }
            },
            |e| eprintln!("microphone error: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(Recording {
        stream,
        buf,
        channels,
        sample_rate,
    })
}

impl Recording {
    /// Stop capture and return mono 16 kHz f32 audio.
    pub fn stop(self) -> Vec<f32> {
        drop(self.stream);
        let raw = self.buf.lock().map(|b| b.clone()).unwrap_or_default();
        to_mono_16k(&raw, self.channels, self.sample_rate)
    }
}

/// Downmix to mono and linear-resample to 16 kHz.
pub fn to_mono_16k(raw: &[f32], channels: usize, sample_rate: u32) -> Vec<f32> {
    let mono: Vec<f32> = if channels <= 1 {
        raw.to_vec()
    } else {
        raw.chunks(channels)
            .map(|f| f.iter().sum::<f32>() / channels as f32)
            .collect()
    };
    if sample_rate == 16_000 || mono.is_empty() {
        return mono;
    }
    let ratio = sample_rate as f64 / 16_000.0;
    let out_len = (mono.len() as f64 / ratio) as usize;
    (0..out_len)
        .map(|i| {
            let pos = i as f64 * ratio;
            let idx = pos as usize;
            let frac = (pos - idx as f64) as f32;
            let a = mono[idx.min(mono.len() - 1)];
            let b = mono[(idx + 1).min(mono.len() - 1)];
            a + (b - a) * frac
        })
        .collect()
}

/// Streaming capture: sends mono 16 kHz chunks (~0.25 s) as they arrive,
/// so recognition can run while the user is still speaking.
pub fn start_streaming() -> Result<(Recording, std::sync::mpsc::Receiver<Vec<f32>>), String> {
    let host = cpal::default_host();
    let device = host.default_input_device().ok_or("no microphone found")?;
    let config = device.default_input_config().map_err(|e| e.to_string())?;
    let channels = config.channels() as usize;
    let sample_rate = config.sample_rate().0;
    let (tx, rx) = std::sync::mpsc::channel::<Vec<f32>>();
    let buf = Arc::new(Mutex::new(Vec::<f32>::new()));
    let sink = Arc::clone(&buf);
    let pending = Arc::new(Mutex::new(Vec::<f32>::new()));
    let pend = Arc::clone(&pending);
    let chunk_native = (sample_rate as usize / 10) * channels; // ~0.1 s, lower latency
    let stream = device
        .build_input_stream(
            &config.into(),
            move |data: &[f32], _| {
                if let Ok(mut b) = sink.lock() {
                    b.extend_from_slice(data);
                }
                if let Ok(mut p) = pend.lock() {
                    p.extend_from_slice(data);
                    if p.len() >= chunk_native {
                        let raw: Vec<f32> = p.drain(..).collect();
                        let _ = tx.send(to_mono_16k(&raw, channels, sample_rate));
                    }
                }
            },
            |e| eprintln!("microphone error: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((Recording { stream, buf, channels, sample_rate }, rx))
}
