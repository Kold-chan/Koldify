//! Ogg Vorbis decoding and audio playback for the Rust Spotify engine.

pub mod eq;
pub mod flac;
pub mod local;
mod mix;
pub mod ogg;
pub mod playback;
#[cfg(target_os = "linux")]
mod pulse;
mod spectrum;
pub use spectrum::Spectrum;

pub use eq::{EqShared, EQ_BANDS, EQ_FREQUENCIES, EQ_MAX_DB};
pub use flac::decode_flac;
pub use local::{decode_file, decode_file_bytes, probe_duration_ms, StreamDecoder};
pub use mix::{Blend, EqBlend, FilterBlend, VolumeBlend};
pub use ogg::{decode_ogg_vorbis, vorbis_info, DecodedAudio};
pub use playback::Player;

/// Detects Ogg/FLAC by magic and decodes into interleaved f32 PCM.
pub fn decode_audio(data: &[u8]) -> Result<DecodedAudio, String> {
    let flac_magic = data.starts_with(b"fLaC")
        || data
            .windows(4)
            .take(64)
            .any(|w| w == b"fLaC");
    if flac_magic {
        decode_flac(data)
    } else {
        decode_ogg_vorbis(data)
    }
}
