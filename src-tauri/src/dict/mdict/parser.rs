use std::fs::File;
use std::io::{Cursor, Read, Seek};
use std::path::Path;

use flate2::read::ZlibDecoder;

use super::super::DictError;
use super::lzo::decompress_lzo1x;

const MAX_MDICT_SECTION_BYTES: u64 = 512 * 1024 * 1024;
const MAX_DECOMPRESSED_BLOCK_BYTES: usize = 64 * 1024 * 1024;
const MAX_PREALLOC_ITEMS: usize = 65_536;

#[derive(Clone, Debug)]
pub(super) struct RecordBlockMeta {
    pub(super) comp_offset: u64,
    pub(super) comp_size: u64,
    pub(super) decomp_offset: u64,
    pub(super) decomp_size: u64,
}

pub(super) struct ParsedMdict {
    pub(super) title: String,
    pub(super) is_utf16: bool,
    pub(super) entries: Vec<(String, u64, u64)>,
    pub(super) record_blocks: Vec<RecordBlockMeta>,
}

fn checked_section_len(len: u64, remaining: u64, label: &str) -> Result<usize, DictError> {
    if len > remaining || len > MAX_MDICT_SECTION_BYTES {
        return Err(DictError::InvalidDatabase(format!(
            "invalid MDict {label} length"
        )));
    }
    usize::try_from(len)
        .map_err(|_| DictError::InvalidDatabase(format!("invalid MDict {label} length")))
}

pub(super) fn parse_mdict_file(path: &Path) -> Result<ParsedMdict, DictError> {
    let mut f = File::open(path)?;
    let file_len = f.metadata()?.len();
    let is_mdd_hint = path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("mdd"));
    parse_mdict_reader(&mut f, file_len, is_mdd_hint)
}

pub(super) fn parse_mdict_bytes(data: &[u8]) -> Result<ParsedMdict, DictError> {
    let mut cursor = Cursor::new(data);
    parse_mdict_reader(&mut cursor, data.len() as u64, false)
}

pub(super) fn parse_mdict_reader<R: Read + Seek>(
    f: &mut R,
    file_len: u64,
    is_mdd_hint: bool,
) -> Result<ParsedMdict, DictError> {
    let header_len_u64 = read_u32_be(f)? as u64;
    if header_len_u64 == 0
        || header_len_u64 > 4 * 1024 * 1024
        || header_len_u64 > file_len.saturating_sub(8)
    {
        return Err(DictError::InvalidDatabase("invalid MDict header length".into()));
    }
    let header_len = header_len_u64 as usize;
    let mut hdr_bytes = vec![0u8; header_len];
    f.read_exact(&mut hdr_bytes)?;
    let _hdr_adler = read_u32_be(f)?;

    let u16s: Vec<u16> = hdr_bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let header_xml = String::from_utf16_lossy(&u16s);
    let version_str = extract_xml_attr(&header_xml, "GeneratedByEngineVersion")
        .or_else(|| extract_xml_attr(&header_xml, "RequiredEngineVersion"))
        .unwrap_or_else(|| "2.0".into());
    let version_num = version_str.trim().parse::<f32>().unwrap_or(2.0);
    let encrypted_raw = extract_xml_attr(&header_xml, "Encrypted").unwrap_or_else(|| "0".into());
    let encrypted_flags: u32 = match encrypted_raw.trim().to_ascii_lowercase().as_str() {
        "yes" | "true" => 1,
        "no" | "false" | "" => 0,
        other => other.parse::<u32>().unwrap_or(0),
    };
    let is_mdd = is_mdd_hint || header_xml.contains("<Library_Data");
    let encoding = extract_xml_attr(&header_xml, "Encoding").unwrap_or_default();
    let title = extract_xml_attr(&header_xml, "Title").unwrap_or_default();
    let is_v2 = version_num >= 2.0;
    let is_utf16 = is_mdd || encoding.to_ascii_uppercase().contains("UTF-16");

    let (num_key_blocks_u64, num_entries_u64, key_index_comp_len_u64, key_blocks_len_u64) =
        if is_v2 {
            let nb = read_u64_be(f)?;
            let ne = read_u64_be(f)?;
            let _kid = read_u64_be(f)?;
            let kic = read_u64_be(f)?;
            let kbl = read_u64_be(f)?;
            let _adler = read_u32_be(f)?;
            (nb, ne, kic, kbl)
        } else {
            let nb = read_u32_be(f)? as u64;
            let ne = read_u32_be(f)? as u64;
            let kil = read_u32_be(f)? as u64;
            let kbl = read_u32_be(f)? as u64;
            (nb, ne, kil, kbl)
        };

    let remaining_after_header = file_len.saturating_sub(f.stream_position()?);
    let key_index_comp_len =
        checked_section_len(key_index_comp_len_u64, remaining_after_header, "key index")?;
    let key_blocks_len = checked_section_len(
        key_blocks_len_u64,
        remaining_after_header.saturating_sub(key_index_comp_len_u64),
        "key blocks",
    )?;
    let num_key_blocks = usize::try_from(num_key_blocks_u64)
        .map_err(|_| DictError::InvalidDatabase("invalid MDict key block count".into()))?;
    let num_entries = usize::try_from(num_entries_u64)
        .map_err(|_| DictError::InvalidDatabase("invalid MDict entry count".into()))?;

    let mut kidx_buf = vec![0u8; key_index_comp_len];
    f.read_exact(&mut kidx_buf)?;
    let kidx_raw = if is_v2 {
        if (encrypted_flags & 2) != 0 && kidx_buf.len() >= 8 {
            let mut key_in = [0u8; 8];
            key_in[..4].copy_from_slice(&kidx_buf[4..8]);
            key_in[4..8].copy_from_slice(&[0x95, 0x36, 0x00, 0x00]);
            let key = ripemd128(&key_in);
            fast_decrypt(&mut kidx_buf[8..], &key);
        }
        decompress_mdict_block(&kidx_buf, None)?
    } else {
        kidx_buf
    };

    let min_kidx_entry_bytes = if is_v2 { 28usize } else { 14usize };
    if num_key_blocks > kidx_raw.len() / min_kidx_entry_bytes + 1 {
        return Err(DictError::InvalidDatabase("truncated key index count".into()));
    }
    let mut key_block_sizes: Vec<(usize, usize)> =
        Vec::with_capacity(num_key_blocks.min(MAX_PREALLOC_ITEMS));
    let mut pos = 0usize;
    let width = if is_utf16 { 2 } else { 1 };
    for _ in 0..num_key_blocks {
        if is_v2 {
            pos = pos.saturating_add(8);
            if pos + 2 > kidx_raw.len() {
                return Err(DictError::InvalidDatabase("truncated v2 key index".into()));
            }
            let fk_len = u16::from_be_bytes([kidx_raw[pos], kidx_raw[pos + 1]]) as usize;
            pos = pos.saturating_add(2 + (fk_len + 1) * width);
            if pos + 2 > kidx_raw.len() {
                return Err(DictError::InvalidDatabase("truncated v2 key index".into()));
            }
            let lk_len = u16::from_be_bytes([kidx_raw[pos], kidx_raw[pos + 1]]) as usize;
            pos = pos.saturating_add(2 + (lk_len + 1) * width);
            if pos + 16 > kidx_raw.len() {
                return Err(DictError::InvalidDatabase("truncated v2 key index sizes".into()));
            }
            let csz = u64::from_be_bytes(kidx_raw[pos..pos + 8].try_into().unwrap()) as usize;
            let dsz = u64::from_be_bytes(kidx_raw[pos + 8..pos + 16].try_into().unwrap()) as usize;
            pos += 16;
            key_block_sizes.push((csz, dsz));
        } else {
            pos = pos.saturating_add(4);
            if pos + 1 > kidx_raw.len() {
                return Err(DictError::InvalidDatabase("truncated v1.2 key index".into()));
            }
            let fk_len = kidx_raw[pos] as usize;
            pos = pos.saturating_add(1 + fk_len * width);
            if pos + 1 > kidx_raw.len() {
                return Err(DictError::InvalidDatabase("truncated v1.2 key index".into()));
            }
            let lk_len = kidx_raw[pos] as usize;
            pos = pos.saturating_add(1 + lk_len * width);
            if pos + 8 > kidx_raw.len() {
                return Err(DictError::InvalidDatabase("truncated v1.2 key index sizes".into()));
            }
            let csz = u32::from_be_bytes(kidx_raw[pos..pos + 4].try_into().unwrap()) as usize;
            let dsz = u32::from_be_bytes(kidx_raw[pos + 4..pos + 8].try_into().unwrap()) as usize;
            pos += 8;
            key_block_sizes.push((csz, dsz));
        }
    }

    let mut all_kb = vec![0u8; key_blocks_len];
    f.read_exact(&mut all_kb)?;
    let mut raw_entries: Vec<(String, u64)> = Vec::with_capacity(num_entries.min(MAX_PREALLOC_ITEMS));
    let mut kb_off = 0usize;
    for (csz, dsz) in key_block_sizes {
        if kb_off.checked_add(csz).is_none_or(|end| end > all_kb.len()) {
            return Err(DictError::InvalidDatabase("truncated key block".into()));
        }
        let decomp = decompress_mdict_block(&all_kb[kb_off..kb_off + csz], Some(dsz))?;
        kb_off += csz;
        let mut p = 0usize;
        while p < decomp.len() {
            let rec_off = if is_v2 {
                if p + 8 > decomp.len() {
                    break;
                }
                let v = u64::from_be_bytes(decomp[p..p + 8].try_into().unwrap());
                p += 8;
                v
            } else {
                if p + 4 > decomp.len() {
                    break;
                }
                let v = u32::from_be_bytes(decomp[p..p + 4].try_into().unwrap()) as u64;
                p += 4;
                v
            };
            let key_str = if is_utf16 {
                let start = p;
                while p + 1 < decomp.len() && !(decomp[p] == 0 && decomp[p + 1] == 0) {
                    p += 2;
                }
                let units: Vec<u16> = decomp[start..p]
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                p = (p + 2).min(decomp.len());
                String::from_utf16_lossy(&units)
            } else {
                let start = p;
                while p < decomp.len() && decomp[p] != 0 {
                    p += 1;
                }
                let s = String::from_utf8_lossy(&decomp[start..p]).into_owned();
                p = (p + 1).min(decomp.len());
                s
            };
            raw_entries.push((key_str.to_ascii_lowercase(), rec_off));
        }
    }

    let num_rec_blocks_u64 = if is_v2 {
        let nb = read_u64_be(f)?;
        let _ne = read_u64_be(f)?;
        let _ril = read_u64_be(f)?;
        let _rdl = read_u64_be(f)?;
        nb
    } else {
        let nb = read_u32_be(f)? as u64;
        let _ne = read_u32_be(f)?;
        let _ril = read_u32_be(f)?;
        let _rdl = read_u32_be(f)?;
        nb
    };
    let remaining_for_rec_meta = file_len.saturating_sub(f.stream_position()?);
    let rec_entry_bytes = if is_v2 { 16u64 } else { 8u64 };
    if num_rec_blocks_u64 > remaining_for_rec_meta / rec_entry_bytes {
        return Err(DictError::InvalidDatabase("invalid MDict record block count".into()));
    }
    let num_rec_blocks = num_rec_blocks_u64 as usize;

    let mut rec_sizes = Vec::with_capacity(num_rec_blocks.min(MAX_PREALLOC_ITEMS));
    for _ in 0..num_rec_blocks {
        if is_v2 {
            rec_sizes.push((read_u64_be(f)?, read_u64_be(f)?));
        } else {
            rec_sizes.push((read_u32_be(f)? as u64, read_u32_be(f)? as u64));
        }
    }

    let mut comp_off = f.stream_position()?;
    let mut decomp_off = 0u64;
    let mut record_blocks = Vec::with_capacity(num_rec_blocks.min(MAX_PREALLOC_ITEMS));
    for (csz, dsz) in rec_sizes {
        let next_comp_off = comp_off
            .checked_add(csz)
            .ok_or_else(|| DictError::InvalidDatabase("MDict record offset overflow".into()))?;
        if csz > MAX_DECOMPRESSED_BLOCK_BYTES as u64
            || dsz > MAX_DECOMPRESSED_BLOCK_BYTES as u64
            || next_comp_off > file_len
        {
            return Err(DictError::InvalidDatabase(
                "MDict record block size exceeds bounds".into(),
            ));
        }
        let next_decomp_off = decomp_off
            .checked_add(dsz)
            .ok_or_else(|| DictError::InvalidDatabase("MDict decompressed offset overflow".into()))?;
        record_blocks.push(RecordBlockMeta {
            comp_offset: comp_off,
            comp_size: csz,
            decomp_offset: decomp_off,
            decomp_size: dsz,
        });
        comp_off = next_comp_off;
        decomp_off = next_decomp_off;
    }

    let mut entries = Vec::with_capacity(raw_entries.len());
    for i in 0..raw_entries.len() {
        let (ref k, off) = raw_entries[i];
        let next_off = if i + 1 < raw_entries.len() {
            raw_entries[i + 1].1
        } else {
            decomp_off
        };
        if off > decomp_off || next_off > decomp_off || next_off < off {
            return Err(DictError::InvalidDatabase(
                "invalid MDict entry record offset".into(),
            ));
        }
        let rec_len = next_off - off;
        if rec_len > MAX_DECOMPRESSED_BLOCK_BYTES as u64 {
            return Err(DictError::InvalidDatabase(
                "MDict entry record length exceeds limit".into(),
            ));
        }
        entries.push((k.clone(), off, rec_len));
    }

    Ok(ParsedMdict {
        title,
        is_utf16,
        entries,
        record_blocks,
    })
}

pub(super) fn decompress_mdict_block(
    block: &[u8],
    expected_decomp_len: Option<usize>,
) -> Result<Vec<u8>, DictError> {
    if block.len() < 8 {
        return Err(DictError::InvalidDatabase("MDict block too short".into()));
    }
    let comp_type = u32::from_be_bytes([block[0], block[1], block[2], block[3]]);
    let expected_adler = u32::from_be_bytes([block[4], block[5], block[6], block[7]]);
    let payload = &block[8..];
    let max_out = match expected_decomp_len {
        Some(len) if len > 0 => len.min(MAX_DECOMPRESSED_BLOCK_BYTES),
        _ => MAX_DECOMPRESSED_BLOCK_BYTES,
    };

    let out = match comp_type {
        0x00000000 => {
            if payload.len() > max_out {
                return Err(DictError::InvalidDatabase(
                    "MDict uncompressed block exceeds limit".into(),
                ));
            }
            payload.to_vec()
        }
        0x01000000 => decompress_lzo1x(payload, max_out)?,
        0x02000000 => {
            let mut dec = ZlibDecoder::new(payload).take((max_out as u64).saturating_add(1));
            let mut out = Vec::new();
            dec.read_to_end(&mut out)?;
            if out.len() > max_out {
                return Err(DictError::InvalidDatabase(
                    "MDict zlib decompressed size limit exceeded".into(),
                ));
            }
            out
        }
        other => {
            return Err(DictError::InvalidDatabase(format!(
                "unsupported MDict compression type 0x{other:08x}"
            )))
        }
    };

    if expected_adler != 0 {
        let actual = adler2::adler32_slice(&out);
        if actual != expected_adler {
            return Err(DictError::InvalidDatabase(format!(
                "MDict block Adler-32 mismatch: expected 0x{expected_adler:08x}, got 0x{actual:08x}"
            )));
        }
    }
    Ok(out)
}

fn read_u32_be<R: Read>(f: &mut R) -> Result<u32, DictError> {
    let mut b = [0u8; 4];
    f.read_exact(&mut b)?;
    Ok(u32::from_be_bytes(b))
}

fn read_u64_be<R: Read>(f: &mut R) -> Result<u64, DictError> {
    let mut b = [0u8; 8];
    f.read_exact(&mut b)?;
    Ok(u64::from_be_bytes(b))
}

fn extract_xml_attr(xml: &str, name: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let needle = format!("{name}={quote}");
        if let Some(idx) = xml.find(&needle) {
            let start = idx + needle.len();
            if let Some(end) = xml[start..].find(quote) {
                return Some(xml[start..start + end].to_string());
            }
        }
    }
    None
}

fn fast_decrypt(data: &mut [u8], key: &[u8]) {
    let mut prev: u8 = 0x36;
    for (i, b) in data.iter_mut().enumerate() {
        let orig = *b;
        let t = orig.rotate_right(4);
        *b = t ^ prev ^ (i as u8) ^ key[i % key.len()];
        prev = orig;
    }
}

fn ripemd128(data: &[u8]) -> [u8; 16] {
    const R1: [usize; 64] = [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15,
        7, 4, 13, 1, 10, 6, 15, 3, 12, 0, 9, 5, 2, 14, 11, 8,
        3, 10, 14, 4, 9, 15, 8, 1, 2, 7, 0, 6, 13, 11, 5, 12,
        1, 9, 11, 10, 0, 8, 12, 4, 13, 3, 7, 15, 14, 5, 6, 2,
    ];
    const R2: [usize; 64] = [
        5, 14, 7, 0, 9, 2, 11, 4, 13, 6, 15, 8, 1, 10, 3, 12,
        6, 11, 3, 7, 0, 13, 5, 10, 14, 15, 8, 12, 4, 9, 1, 2,
        15, 5, 1, 3, 7, 14, 6, 9, 11, 8, 12, 2, 10, 0, 4, 13,
        8, 6, 4, 1, 3, 11, 15, 0, 5, 12, 2, 13, 9, 7, 10, 14,
    ];
    const S1: [u32; 64] = [
        11, 14, 15, 12, 5, 8, 7, 9, 11, 13, 14, 15, 6, 7, 9, 8,
        7, 6, 8, 13, 11, 9, 7, 15, 7, 12, 15, 9, 11, 7, 13, 12,
        11, 13, 6, 7, 14, 9, 13, 15, 14, 8, 13, 6, 5, 12, 7, 5,
        11, 12, 14, 15, 14, 15, 9, 8, 9, 14, 5, 6, 8, 6, 5, 12,
    ];
    const S2: [u32; 64] = [
        8, 9, 9, 11, 13, 15, 15, 5, 7, 7, 8, 11, 14, 14, 12, 6,
        9, 13, 15, 7, 12, 8, 9, 11, 7, 7, 12, 7, 6, 15, 13, 11,
        9, 7, 15, 11, 8, 6, 6, 14, 12, 13, 5, 14, 13, 13, 7, 5,
        15, 5, 8, 11, 14, 14, 6, 14, 6, 9, 12, 9, 12, 5, 15, 8,
    ];

    let mut msg = data.to_vec();
    let orig_bits = (msg.len() as u64) * 8;
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&orig_bits.to_le_bytes());

    let mut h = [0x67452301u32, 0xEFCDAB89, 0x98BADCFE, 0x10325476];
    for chunk in msg.chunks_exact(64) {
        let mut x = [0u32; 16];
        for (i, w) in chunk.chunks_exact(4).enumerate() {
            x[i] = u32::from_le_bytes([w[0], w[1], w[2], w[3]]);
        }
        let (mut a1, mut b1, mut c1, mut d1) = (h[0], h[1], h[2], h[3]);
        let (mut a2, mut b2, mut c2, mut d2) = (h[0], h[1], h[2], h[3]);
        for j in 0..64 {
            let (t1, t2) = if j < 16 {
                let f1 = b1 ^ c1 ^ d1;
                let f4 = (b2 & d2) | (c2 & !d2);
                (
                    a1.wrapping_add(f1).wrapping_add(x[R1[j]]),
                    a2.wrapping_add(f4).wrapping_add(x[R2[j]]).wrapping_add(0x50A28BE6),
                )
            } else if j < 32 {
                let f2 = (b1 & c1) | (!b1 & d1);
                let f3 = (b2 | !c2) ^ d2;
                (
                    a1.wrapping_add(f2).wrapping_add(x[R1[j]]).wrapping_add(0x5A827999),
                    a2.wrapping_add(f3).wrapping_add(x[R2[j]]).wrapping_add(0x5C4DD124),
                )
            } else if j < 48 {
                let f3 = (b1 | !c1) ^ d1;
                let f2 = (b2 & c2) | (!b2 & d2);
                (
                    a1.wrapping_add(f3).wrapping_add(x[R1[j]]).wrapping_add(0x6ED9EBA1),
                    a2.wrapping_add(f2).wrapping_add(x[R2[j]]).wrapping_add(0x6D703EF3),
                )
            } else {
                let f4 = (b1 & d1) | (c1 & !d1);
                let f1 = b2 ^ c2 ^ d2;
                (
                    a1.wrapping_add(f4).wrapping_add(x[R1[j]]).wrapping_add(0x8F1BBCDC),
                    a2.wrapping_add(f1).wrapping_add(x[R2[j]]),
                )
            };
            let t1 = t1.rotate_left(S1[j]);
            let t2 = t2.rotate_left(S2[j]);
            a1 = d1;
            d1 = c1;
            c1 = b1;
            b1 = t1;
            a2 = d2;
            d2 = c2;
            c2 = b2;
            b2 = t2;
        }
        let t = h[1].wrapping_add(c1).wrapping_add(d2);
        h[1] = h[2].wrapping_add(d1).wrapping_add(a2);
        h[2] = h[3].wrapping_add(a1).wrapping_add(b2);
        h[3] = h[0].wrapping_add(b1).wrapping_add(c2);
        h[0] = t;
    }
    let mut out = [0u8; 16];
    for (i, w) in h.iter().enumerate() {
        out[i * 4..(i + 1) * 4].copy_from_slice(&w.to_le_bytes());
    }
    out
}
