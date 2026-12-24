use super::super::DictError;

/// Safe, bounds-checked pure-Rust LZO1X decompressor for MDict `0x01000000` blocks.
/// Enforces `max_output` on every write to prevent decompression bombs and OOMs.
pub(crate) fn decompress_lzo1x(input: &[u8], max_output: usize) -> Result<Vec<u8>, DictError> {
    if input.is_empty() {
        return Err(DictError::InvalidDatabase("empty LZO1X block".into()));
    }

    let mut out = Vec::with_capacity(input.len().saturating_mul(2).min(max_output).min(65_536));
    let mut ip = 0usize;

    let read_byte = |ip: &mut usize| -> Result<u8, DictError> {
        if *ip >= input.len() {
            return Err(DictError::InvalidDatabase("truncated LZO1X stream".into()));
        }
        let b = input[*ip];
        *ip += 1;
        Ok(b)
    };

    let mut t: usize;
    let first = input[ip];
    let mut skip_first_literal_run = false;

    if first > 17 {
        t = (first as usize) - 17;
        ip += 1;
        if t < 4 {
            copy_literals(input, &mut ip, &mut out, t, max_output)?;
            t = read_byte(&mut ip)? as usize;
            skip_first_literal_run = true;
        } else {
            copy_literals(input, &mut ip, &mut out, t, max_output)?;
            t = read_byte(&mut ip)? as usize;
            if t >= 16 {
                skip_first_literal_run = true;
            } else {
                let m_pos = out
                    .len()
                    .checked_sub(1 + 0x0800 + (t >> 2) + ((read_byte(&mut ip)? as usize) << 2))
                    .ok_or_else(|| DictError::InvalidDatabase("LZO1X match underflow".into()))?;
                copy_match(&mut out, m_pos, 3, max_output)?;
                let trail = t & 3;
                if trail > 0 {
                    copy_literals(input, &mut ip, &mut out, trail, max_output)?;
                    t = read_byte(&mut ip)? as usize;
                    skip_first_literal_run = true;
                } else {
                    t = read_byte(&mut ip)? as usize;
                    skip_first_literal_run = false;
                }
            }
        }
    } else {
        t = read_byte(&mut ip)? as usize;
    }

    loop {
        if !skip_first_literal_run && t < 16 {
            let mut lit_len = t;
            if lit_len == 0 {
                let mut extra = 0usize;
                while ip < input.len() && input[ip] == 0 {
                    extra = extra
                        .checked_add(255)
                        .ok_or_else(|| DictError::InvalidDatabase("LZO1X length overflow".into()))?;
                    ip += 1;
                }
                lit_len = 15usize
                    .checked_add(extra)
                    .and_then(|v| v.checked_add(read_byte(&mut ip).ok()? as usize))
                    .ok_or_else(|| DictError::InvalidDatabase("LZO1X literal length overflow".into()))?;
            }
            copy_literals(input, &mut ip, &mut out, lit_len + 3, max_output)?;

            t = read_byte(&mut ip)? as usize;
            if t < 16 {
                let m_pos = out
                    .len()
                    .checked_sub(1 + 0x0800 + (t >> 2) + ((read_byte(&mut ip)? as usize) << 2))
                    .ok_or_else(|| DictError::InvalidDatabase("LZO1X match underflow".into()))?;
                copy_match(&mut out, m_pos, 3, max_output)?;
                let trail = t & 3;
                if trail > 0 {
                    copy_literals(input, &mut ip, &mut out, trail, max_output)?;
                    t = read_byte(&mut ip)? as usize;
                } else {
                    t = read_byte(&mut ip)? as usize;
                    continue;
                }
            }
        }
        skip_first_literal_run = false;

        // Match loop
        loop {
            let (m_pos, m_len, state_lit) = if t >= 64 {
                let b = read_byte(&mut ip)? as usize;
                let dist = 1 + ((t >> 2) & 7) + (b << 3);
                let m_pos = out
                    .len()
                    .checked_sub(dist)
                    .ok_or_else(|| DictError::InvalidDatabase("LZO1X M2 underflow".into()))?;
                let m_len = (t >> 5) - 1 + 2;
                (m_pos, m_len, t & 3)
            } else if t >= 32 {
                let mut m_len = t & 31;
                if m_len == 0 {
                    let mut extra = 0usize;
                    while ip < input.len() && input[ip] == 0 {
                        extra = extra.checked_add(255).ok_or_else(|| {
                            DictError::InvalidDatabase("LZO1X M3 length overflow".into())
                        })?;
                        ip += 1;
                    }
                    m_len = 31usize
                        .checked_add(extra)
                        .and_then(|v| v.checked_add(read_byte(&mut ip).ok()? as usize))
                        .ok_or_else(|| DictError::InvalidDatabase("LZO1X M3 length overflow".into()))?;
                }
                let b0 = read_byte(&mut ip)? as usize;
                let b1 = read_byte(&mut ip)? as usize;
                let dist = 1 + (b0 >> 2) + (b1 << 6);
                let m_pos = out
                    .len()
                    .checked_sub(dist)
                    .ok_or_else(|| DictError::InvalidDatabase("LZO1X M3 underflow".into()))?;
                (m_pos, m_len + 2, b0 & 3)
            } else if t >= 16 {
                let mut m_len = t & 7;
                let high = (t & 8) << 11;
                if m_len == 0 {
                    let mut extra = 0usize;
                    while ip < input.len() && input[ip] == 0 {
                        extra = extra.checked_add(255).ok_or_else(|| {
                            DictError::InvalidDatabase("LZO1X M4 length overflow".into())
                        })?;
                        ip += 1;
                    }
                    m_len = 7usize
                        .checked_add(extra)
                        .and_then(|v| v.checked_add(read_byte(&mut ip).ok()? as usize))
                        .ok_or_else(|| DictError::InvalidDatabase("LZO1X M4 length overflow".into()))?;
                }
                let b0 = read_byte(&mut ip)? as usize;
                let b1 = read_byte(&mut ip)? as usize;
                let dist = high + (b0 >> 2) + (b1 << 6);
                if dist == 0 {
                    // End-of-stream marker (0x11 0x00 0x00)
                    return Ok(out);
                }
                let m_pos = out
                    .len()
                    .checked_sub(dist + 0x4000)
                    .ok_or_else(|| DictError::InvalidDatabase("LZO1X M4 underflow".into()))?;
                (m_pos, m_len + 2, b0 & 3)
            } else {
                let b = read_byte(&mut ip)? as usize;
                let dist = 1 + (t >> 2) + (b << 2);
                let m_pos = out
                    .len()
                    .checked_sub(dist)
                    .ok_or_else(|| DictError::InvalidDatabase("LZO1X M1 underflow".into()))?;
                (m_pos, 2, t & 3)
            };

            copy_match(&mut out, m_pos, m_len, max_output)?;

            if state_lit == 0 {
                t = read_byte(&mut ip)? as usize;
                break;
            }
            copy_literals(input, &mut ip, &mut out, state_lit, max_output)?;
            t = read_byte(&mut ip)? as usize;
            if t < 16 {
                // After trailing literals, t < 16 is an M1 match in the match loop
                continue;
            }
        }
    }
}

fn copy_literals(
    input: &[u8],
    ip: &mut usize,
    out: &mut Vec<u8>,
    count: usize,
    max_output: usize,
) -> Result<(), DictError> {
    let end = ip
        .checked_add(count)
        .filter(|&e| e <= input.len())
        .ok_or_else(|| DictError::InvalidDatabase("LZO1X literal out of bounds".into()))?;
    if out.len().saturating_add(count) > max_output {
        return Err(DictError::InvalidDatabase(
            "LZO1X decompressed size limit exceeded".into(),
        ));
    }
    out.extend_from_slice(&input[*ip..end]);
    *ip = end;
    Ok(())
}

fn copy_match(
    out: &mut Vec<u8>,
    m_pos: usize,
    m_len: usize,
    max_output: usize,
) -> Result<(), DictError> {
    if out.len().saturating_add(m_len) > max_output {
        return Err(DictError::InvalidDatabase(
            "LZO1X decompressed size limit exceeded".into(),
        ));
    }
    for i in 0..m_len {
        let byte = out
            .get(m_pos + i)
            .copied()
            .ok_or_else(|| DictError::InvalidDatabase("LZO1X match index out of bounds".into()))?;
        out.push(byte);
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn encode_lzo1x_literals_and_eof(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len() + 8);
    if !raw.is_empty() {
        let len = raw.len();
        if len <= 238 {
            out.push((len + 17) as u8);
        } else if len <= 18 {
            out.push((len - 3) as u8);
        } else {
            out.push(0);
            let mut rem = len - 18;
            while rem > 255 {
                out.push(0);
                rem -= 255;
            }
            out.push(rem as u8);
        }
        out.extend_from_slice(raw);
    }
    // LZO1X EOF marker: 0x11 0x00 0x00
    out.extend_from_slice(&[0x11, 0x00, 0x00]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_lzo1x_literal_and_backreference_streams() {
        // Test short literal stream
        let short = b"hello world";
        let enc_short = encode_lzo1x_literals_and_eof(short);
        assert_eq!(decompress_lzo1x(&enc_short, 1024).unwrap(), short);

        // Test long literal stream (> 255 bytes)
        let long: Vec<u8> = (0..600).map(|i| (i % 251) as u8).collect();
        let enc_long = encode_lzo1x_literals_and_eof(&long);
        assert_eq!(decompress_lzo1x(&enc_long, 4096).unwrap(), long);

        // Test M2 backreference: emit "abcd" (literal 4 => 17+4 = 21), then copy 4 bytes from dist=4:
        // M2: t >= 64: m_len = (t >> 5) - 1 + 2 = 4 => (t >> 5) = 3 => 0x60;
        // dist = 1 + ((t >> 2) & 7) + (b << 3) = 4 => (t >> 2)&7 = 3 => 0x0c; trail=0 => t = 0x6c, b = 0x00
        let stream = [21u8, b'a', b'b', b'c', b'd', 0x6c, 0x00, 0x11, 0x00, 0x00];
        assert_eq!(decompress_lzo1x(&stream, 64).unwrap(), b"abcdabcd");
    }

    #[test]
    fn rejects_lzo1x_decompression_bomb_and_truncated_input() {
        // Crafted overlapping match that attempts to repeat 'a' many times beyond limit
        // Emit 'a' (literal 1 -> first=18, 'a'), then M3 match of length 31+255+2 = 288 at dist=1
        let bomb = [18u8, b'a', 32, 0, 255, 0, 0, 0x11, 0x00, 0x00];
        let err = decompress_lzo1x(&bomb, 64).unwrap_err();
        assert!(err.to_string().contains("limit exceeded"));

        assert!(decompress_lzo1x(&[], 64).is_err());
        assert!(decompress_lzo1x(&[0x6c], 64).is_err());
    }
}
