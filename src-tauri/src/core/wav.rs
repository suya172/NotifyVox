use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt};

use crate::core::models::WavHeader;

#[derive(Debug, Error)]
pub enum WavParseError {
    #[error("WAV ヘッダの読み取り中にストリームが終了しました")]
    UnexpectedEof,
    #[error("有効な RIFF/WAVE ヘッダではありません")]
    InvalidRiffHeader,
    #[error("不正な WAV チャンクサイズです: {0} ({1})")]
    InvalidChunkSize(String, u32),
    #[error("WAV fmt チャンクが 16 バイト未満です")]
    FmtChunkTooSmall,
    #[error("未対応の WAV フォーマット種別です: {0}")]
    UnsupportedAudioFormat(u16),
    #[error("fmt チャンクより先に data チャンクが出現しました")]
    DataBeforeFmt,
    #[error("IO エラー: {0}")]
    Io(#[from] std::io::Error),
}

/// VOICEVOX が返却する WAV ストリームの先頭から PCM フォーマット情報を抽出し、
/// ストリーム位置を data チャンク先頭（生 PCM データの開始位置）まで進めるパーサー。
pub async fn read_wav_header<R: AsyncRead + Unpin>(reader: &mut R) -> Result<WavHeader, WavParseError> {
    let mut riff_buf = [0u8; 12];
    read_exact_or_eof(reader, &mut riff_buf).await?;

    if &riff_buf[0..4] != b"RIFF" || &riff_buf[8..12] != b"WAVE" {
        return Err(WavParseError::InvalidRiffHeader);
    }

    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut bits_per_sample = 0u16;
    let mut found_fmt = false;

    let mut chunk_header = [0u8; 8];
    loop {
        read_exact_or_eof(reader, &mut chunk_header).await?;
        let chunk_id = std::str::from_utf8(&chunk_header[0..4]).unwrap_or("????");
        let chunk_size = u32::from_le_bytes(chunk_header[4..8].try_into().unwrap());

        if chunk_size > 64 * 1024 * 1024 && chunk_id != "data" {
            return Err(WavParseError::InvalidChunkSize(chunk_id.to_string(), chunk_size));
        }

        if chunk_id == "fmt " {
            if chunk_size < 16 {
                return Err(WavParseError::FmtChunkTooSmall);
            }
            let mut fmt_buf = vec![0u8; chunk_size as usize];
            read_exact_or_eof(reader, &mut fmt_buf).await?;

            let audio_format = u16::from_le_bytes(fmt_buf[0..2].try_into().unwrap());
            if audio_format != 1 {
                return Err(WavParseError::UnsupportedAudioFormat(audio_format));
            }

            channels = u16::from_le_bytes(fmt_buf[2..4].try_into().unwrap());
            sample_rate = u32::from_le_bytes(fmt_buf[4..8].try_into().unwrap());
            bits_per_sample = u16::from_le_bytes(fmt_buf[14..16].try_into().unwrap());
            found_fmt = true;
        } else if chunk_id == "data" {
            if !found_fmt {
                return Err(WavParseError::DataBeforeFmt);
            }
            return Ok(WavHeader {
                sample_rate,
                channels,
                bits_per_sample,
            });
        } else {
            let skip_bytes = (chunk_size as usize) + ((chunk_size as usize) & 1);
            skip_exact(reader, skip_bytes).await?;
        }
    }
}

async fn read_exact_or_eof<R: AsyncRead + Unpin>(
    reader: &mut R,
    buf: &mut [u8],
) -> Result<(), WavParseError> {
    match reader.read_exact(buf).await {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => Err(WavParseError::UnexpectedEof),
        Err(e) => Err(WavParseError::Io(e)),
    }
}

async fn skip_exact<R: AsyncRead + Unpin>(reader: &mut R, mut count: usize) -> Result<(), WavParseError> {
    let mut scratch = [0u8; 1024];
    while count > 0 {
        let to_read = count.min(scratch.len());
        let n = reader.read(&mut scratch[..to_read]).await?;
        if n == 0 {
            return Err(WavParseError::UnexpectedEof);
        }
        count -= n;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Cursor;

    use super::*;

    pub fn build_test_wav(sample_rate: u32, channels: u16, bits_per_sample: u16, pcm: &[u8]) -> Vec<u8> {
        let byte_rate = sample_rate * (channels as u32) * (bits_per_sample as u32 / 8);
        let block_align = channels * (bits_per_sample / 8);

        let mut buf = Vec::new();
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&(36u32 + pcm.len() as u32).to_le_bytes());
        buf.extend_from_slice(b"WAVE");
        buf.extend_from_slice(b"fmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&channels.to_le_bytes());
        buf.extend_from_slice(&sample_rate.to_le_bytes());
        buf.extend_from_slice(&byte_rate.to_le_bytes());
        buf.extend_from_slice(&block_align.to_le_bytes());
        buf.extend_from_slice(&bits_per_sample.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
        buf.extend_from_slice(pcm);
        buf
    }

    #[tokio::test]
    async fn wav_header_parser_parses_standard_44_byte_wav_and_positions_at_pcm_data() {
        let pcm = [0x10u8, 0x20, 0x30, 0x40];
        let wav = build_test_wav(24000, 1, 16, &pcm);

        let mut cursor = Cursor::new(wav);
        let header = read_wav_header(&mut cursor).await.unwrap();

        assert_eq!(24000, header.sample_rate);
        assert_eq!(1, header.channels);
        assert_eq!(16, header.bits_per_sample);

        let mut remaining = [0u8; 4];
        cursor.read_exact(&mut remaining).await.unwrap();
        assert_eq!(pcm, remaining);
    }
}
