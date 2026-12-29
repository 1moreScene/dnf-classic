//! SoundPacks 内的双声道 Vorbis 由 EFFECT 组管理。以末页的 granule position 控制长度。
use super::Pcm;
use anyhow::{Context, Result, ensure};
use bytes::Bytes;
use lewton::inside_ogg::OggStreamReader;
use std::io::Cursor;

/// 声道和频率遵循已核实的样本。只取所需起音，完整预读仍在音效文件线程进行。
pub(super) fn decode(raw: &[u8], limit: Option<usize>) -> Result<(Pcm, usize)> {
    let mut reader = OggStreamReader::new(Cursor::new(raw))?;
    ensure!(
        reader.ident_hdr.audio_channels == 2
            && reader.ident_hdr.audio_sample_rate == super::super::RATE,
        "unsupported Ogg effect format"
    );
    let end = raw
        .windows(4)
        .rposition(|b| b == b"OggS")
        .context("missing last Ogg page")?;
    let page = raw.get(end..).context("missing Ogg page")?;
    ensure!(
        page.len() >= 27 && page[5] & 4 != 0,
        "missing end of Ogg stream"
    );
    let frames = usize::try_from(u64::from_le_bytes(page[6..14].try_into()?))?;
    let count = limit.map_or(frames, |n| n.min(frames));
    let bytes = count.checked_mul(4).context("invalid Ogg sample length")?;
    let mut data = Vec::new();
    while data.len() < bytes {
        let packet = reader
            .read_dec_packet_itl()?
            .context("truncated Ogg effect")?;
        ensure!(packet.len().is_multiple_of(2), "invalid stereo packet");
        for s in packet.into_iter().take((bytes - data.len()) / 2) {
            data.extend_from_slice(&s.to_le_bytes());
        }
    }
    Ok((Pcm::Stereo16(Bytes::from(data)), frames))
}
