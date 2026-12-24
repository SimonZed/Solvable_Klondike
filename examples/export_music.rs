//! Write the background music to a WAV file, to listen to it outside the game.
//!
//! `cargo run --release --example export_music -- target/music.wav`

use std::fs;

use solvable_klondike::music::{render, CHANNELS, SAMPLE_RATE};

fn main() -> std::io::Result<()> {
    let path = std::env::args().nth(1).unwrap_or_else(|| "target/music.wav".into());
    let data: Vec<u8> = render().iter().flat_map(|sample| sample.to_le_bytes()).collect();
    let frame = CHANNELS * 2;

    let mut wav = Vec::with_capacity(44 + data.len());
    wav.extend(b"RIFF");
    wav.extend((36 + data.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(CHANNELS.to_le_bytes());
    wav.extend(SAMPLE_RATE.to_le_bytes());
    wav.extend((SAMPLE_RATE * frame as u32).to_le_bytes());
    wav.extend(frame.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend((data.len() as u32).to_le_bytes());
    wav.extend(data);
    fs::write(&path, wav)?;
    println!("Wrote {path}");
    Ok(())
}
