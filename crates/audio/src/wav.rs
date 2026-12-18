//! 16-bit PCM WAV writer for offline renders (CI artifacts, tests).

use std::io::{self, Write};

pub fn write_wav<W: Write>(mut w: W, rate: u32, channels: u16, samples: &[f32]) -> io::Result<()> {
    let data_len = (samples.len() * 2) as u32;
    w.write_all(b"RIFF")?;
    w.write_all(&(36 + data_len).to_le_bytes())?;
    w.write_all(b"WAVEfmt ")?;
    w.write_all(&16u32.to_le_bytes())?;
    w.write_all(&1u16.to_le_bytes())?;
    w.write_all(&channels.to_le_bytes())?;
    w.write_all(&rate.to_le_bytes())?;
    w.write_all(&(rate * u32::from(channels) * 2).to_le_bytes())?;
    w.write_all(&(channels * 2).to_le_bytes())?;
    w.write_all(&16u16.to_le_bytes())?;
    w.write_all(b"data")?;
    w.write_all(&data_len.to_le_bytes())?;
    let mut buf = Vec::with_capacity(samples.len() * 2);
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        buf.extend_from_slice(&v.to_le_bytes());
    }
    w.write_all(&buf)
}

#[cfg(test)]
mod tests {
    #[test]
    fn header_size() {
        let mut v = Vec::new();
        super::write_wav(&mut v, 48_000, 2, &[0.0, 0.5, -0.5, 1.0]).unwrap();
        assert_eq!(v.len(), 44 + 8);
        assert_eq!(&v[0..4], b"RIFF");
        assert_eq!(i16::from_le_bytes([v[46], v[47]]), 16384);
    }
}
