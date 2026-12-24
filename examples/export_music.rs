//! Write each piece of background music to a WAV file, to listen to it outside
//! the game.
//!
//! `cargo run --release --example export_music -- target`

use std::path::Path;
use std::time::Instant;
use std::{fs, thread};

use solvable_klondike::music::{render, CHANNELS, SAMPLE_RATE};
use solvable_klondike::tunes::{Tune, TUNES};

fn main() {
    let folder = std::env::args().nth(1).unwrap_or_else(|| "target".into());
    let folder = Path::new(&folder);
    thread::scope(|scope| {
        for tune in &TUNES {
            scope.spawn(move || export(tune, folder).unwrap());
        }
    });
}

fn export(tune: &Tune, folder: &Path) -> std::io::Result<()> {
    let start = Instant::now();
    let samples = render(tune);
    let time = start.elapsed();
    let data: Vec<u8> = samples.iter().flat_map(|sample| sample.to_le_bytes()).collect();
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
    let path = folder.join(format!("{}.wav", tune.name));
    fs::write(&path, wav)?;
    println!("Wrote {} ({} ms to prepare)", path.display(), time.as_millis());
    Ok(())
}
