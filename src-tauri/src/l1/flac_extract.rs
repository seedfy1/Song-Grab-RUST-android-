//! 纯 Rust 从 fMP4 的 dfLa 盒 + mdat samples 拼出裸 FLAC。
//!
//! 音频字节原样搬运，不转码；支持 fragmented MP4（moof/mdat）与普通 stbl 采样表两种布局。

use std::io::{Read, Seek, SeekFrom, Write};

use crate::l0::error::{AppError, ErrorCode};

#[derive(Debug, Clone, Copy)]
struct BoxSpan {
    start: u64,
    size: u64,
    hdr: usize,
    kind: [u8; 4],
}

impl BoxSpan {
    fn end(&self) -> u64 {
        self.start + self.size
    }
}

fn read_box_header<R: Read + Seek>(src: &mut R, pos: u64, file_len: u64) -> Result<Option<BoxSpan>, AppError> {
    if pos + 8 > file_len {
        return Ok(None);
    }
    src.seek(SeekFrom::Start(pos))?;
    let mut hdr = [0u8; 16];
    src.read_exact(&mut hdr[..8])?;
    let size32 = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as u64;
    let mut kind = [0u8; 4];
    kind.copy_from_slice(&hdr[4..8]);
    let (size, hdr_len) = if size32 == 1 {
        if pos + 16 > file_len {
            return Ok(None);
        }
        src.read_exact(&mut hdr[8..16])?;
        let size64 = u64::from_be_bytes([
            hdr[8], hdr[9], hdr[10], hdr[11], hdr[12], hdr[13], hdr[14], hdr[15],
        ]);
        (size64, 16u64)
    } else if size32 == 0 {
        (file_len - pos, 8u64)
    } else {
        (size32, 8u64)
    };
    if size < hdr_len || pos.checked_add(size).is_none_or(|end| end > file_len) {
        return Ok(None);
    }
    Ok(Some(BoxSpan { start: pos, size, hdr: hdr_len as usize, kind }))
}

fn parse_boxes(buf: &[u8], start: usize, end: usize) -> Vec<(usize, usize, usize, [u8; 4])> {
    let mut out = Vec::new();
    let mut pos = start;
    while pos + 8 <= end {
        let size32 = u32::from_be_bytes([buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]]) as usize;
        let mut kind = [0u8; 4];
        kind.copy_from_slice(&buf[pos + 4..pos + 8]);
        let (size, hdr) = if size32 == 1 {
            if pos + 16 > end {
                break;
            }
            let mut bytes = [0u8; 8];
            bytes.copy_from_slice(&buf[pos + 8..pos + 16]);
            (u64::from_be_bytes(bytes) as usize, 16usize)
        } else if size32 == 0 {
            (end - pos, 8usize)
        } else {
            (size32, 8usize)
        };
        if size < hdr || pos + size > end {
            break;
        }
        out.push((pos, pos + hdr, size, kind));
        pos += size;
    }
    out
}

fn be_u32(buf: &[u8], off: usize) -> Option<u32> {
    let bytes = buf.get(off..off + 4)?;
    Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn be_u64(buf: &[u8], off: usize) -> Option<u64> {
    let bytes = buf.get(off..off + 8)?;
    Some(u64::from_be_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]))
}

fn find_child<'a>(
    children: &'a [(usize, usize, usize, [u8; 4])],
    kind: &[u8; 4],
) -> Option<&'a (usize, usize, usize, [u8; 4])> {
    children.iter().find(|c| &c.3 == kind)
}

fn find_df_la_meta_from_stsd(buf: &[u8], stsd_start: usize, stsd_end: usize) -> Option<Vec<u8>> {
    // stsd: fullbox(4) + entry_count(4) + sample entries
    let mut pos = stsd_start + 8;
    while pos + 8 <= stsd_end {
        let entries = parse_boxes(buf, pos, stsd_end);
        let Some(entry) = entries.first() else { break };
        let (entry_start, entry_payload, entry_size, _entry_kind) = *entry;
        let entry_end = entry_start + entry_size;
        let mut child_pos = entry_payload + 8; // sample entry: reserved(6) + data_reference_index(2)
        while child_pos + 8 <= entry_end {
            let children = parse_boxes(buf, child_pos, entry_end);
            let Some(child) = children.first() else { break };
            let (c_start, c_payload, c_size, c_kind) = *child;
            if &c_kind == b"dfLa" {
                let c_end = c_start + c_size;
                if c_payload + 4 <= c_end {
                    // dfLa 是 fullbox：跳过 version/flags 4 字节，保留 FLAC metadata blocks
                    return Some(buf[c_payload + 4..c_end].to_vec());
                }
                return None;
            }
            child_pos += c_size;
        }
        pos += entry_size;
    }
    None
}

struct AudioStbl {
    track_id: u32,
    df_la_meta: Vec<u8>,
    stsz_default: u32,
    stsz_count: u32,
    stsz_sizes: Vec<u32>,
    stsc: Vec<(u32, u32)>,
    stco: Vec<u64>,
}

fn parse_audio_stbl(moov_buf: &[u8], moov_payload: usize, moov_end: usize) -> Option<AudioStbl> {
    let moov_children = parse_boxes(moov_buf, moov_payload, moov_end);
    for trak in moov_children.iter().filter(|c| &c.3 == b"trak") {
        let (trak_start, trak_payload, trak_size, _) = *trak;
        let trak_end = trak_start + trak_size;
        let trak_children = parse_boxes(moov_buf, trak_payload, trak_end);
        let track_id = find_child(&trak_children, b"tkhd").and_then(|tkhd| {
            let (_, p, _, _) = *tkhd;
            be_u32(moov_buf, p + 12)
        }).unwrap_or(0);
        let Some(mdia) = find_child(&trak_children, b"mdia") else { continue };
        let (mdia_start, mdia_payload, mdia_size, _) = *mdia;
        let mdia_children = parse_boxes(moov_buf, mdia_payload, mdia_start + mdia_size);
        let Some(minf) = find_child(&mdia_children, b"minf") else { continue };
        let (minf_start, minf_payload, minf_size, _) = *minf;
        let minf_children = parse_boxes(moov_buf, minf_payload, minf_start + minf_size);
        let Some(stbl) = find_child(&minf_children, b"stbl") else { continue };
        let (stbl_start, stbl_payload, stbl_size, _) = *stbl;
        let stbl_children = parse_boxes(moov_buf, stbl_payload, stbl_start + stbl_size);

        let df_la_meta = find_child(&stbl_children, b"stsd").and_then(|stsd| {
            let (s, p, sz, _) = *stsd;
            find_df_la_meta_from_stsd(moov_buf, p, s + sz)
        });
        let Some(df_la_meta) = df_la_meta else { continue };

        let mut stsz_default = 0u32;
        let mut stsz_count = 0u32;
        let mut stsz_sizes = Vec::new();
        if let Some(stsz) = find_child(&stbl_children, b"stsz") {
            let (_, p, sz, _) = *stsz;
            let end = p + sz;
            if p + 12 <= end {
                stsz_default = be_u32(moov_buf, p + 4).unwrap_or(0);
                stsz_count = be_u32(moov_buf, p + 8).unwrap_or(0);
                if stsz_default == 0 {
                    let mut off = p + 12;
                    while off + 4 <= end {
                        stsz_sizes.push(be_u32(moov_buf, off).unwrap_or(0));
                        off += 4;
                    }
                }
            }
        }
        let mut stsc = Vec::new();
        if let Some(entry) = find_child(&stbl_children, b"stsc") {
            let (_, p, sz, _) = *entry;
            let end = p + sz;
            let count = if p + 8 <= end { be_u32(moov_buf, p + 4).unwrap_or(0) } else { 0 };
            let mut off = p + 8;
            for _ in 0..count {
                if off + 12 > end {
                    break;
                }
                let first_chunk = be_u32(moov_buf, off).unwrap_or(0);
                let samples_per_chunk = be_u32(moov_buf, off + 4).unwrap_or(0);
                stsc.push((first_chunk, samples_per_chunk));
                off += 12;
            }
        }
        let mut stco = Vec::new();
        if let Some(entry) = find_child(&stbl_children, b"stco") {
            let (_, p, sz, _) = *entry;
            let end = p + sz;
            let count = if p + 8 <= end { be_u32(moov_buf, p + 4).unwrap_or(0) } else { 0 };
            let mut off = p + 8;
            for _ in 0..count {
                if off + 4 > end {
                    break;
                }
                stco.push(be_u32(moov_buf, off).unwrap_or(0) as u64);
                off += 4;
            }
        } else if let Some(entry) = find_child(&stbl_children, b"co64") {
            let (_, p, sz, _) = *entry;
            let end = p + sz;
            let count = if p + 8 <= end { be_u32(moov_buf, p + 4).unwrap_or(0) } else { 0 };
            let mut off = p + 8;
            for _ in 0..count {
                if off + 8 > end {
                    break;
                }
                stco.push(be_u64(moov_buf, off).unwrap_or(0));
                off += 8;
            }
        }

        return Some(AudioStbl {
            track_id,
            df_la_meta,
            stsz_default,
            stsz_count,
            stsz_sizes,
            stsc,
            stco,
        });
    }
    None
}

fn copy_range<R: Read + Seek, W: Write>(
    src: &mut R,
    out: &mut W,
    offset: u64,
    size: u64,
) -> Result<(), AppError> {
    src.seek(SeekFrom::Start(offset))?;
    let mut remaining = size;
    let mut buf = [0u8; 64 * 1024];
    while remaining > 0 {
        let want = remaining.min(buf.len() as u64) as usize;
        src.read_exact(&mut buf[..want])?;
        out.write_all(&buf[..want])?;
        remaining -= want as u64;
    }
    Ok(())
}

fn extract_fragment_samples<R: Read + Seek, W: Write>(
    src: &mut R,
    out: &mut W,
    moof: BoxSpan,
    audio: &AudioStbl,
) -> Result<u64, AppError> {
    let mut moof_buf = vec![0u8; moof.size as usize];
    src.seek(SeekFrom::Start(moof.start))?;
    src.read_exact(&mut moof_buf)?;
    let moof_children = parse_boxes(&moof_buf, moof.hdr, moof_buf.len());
    let mut total = 0u64;
    for traf in moof_children.iter().filter(|c| &c.3 == b"traf") {
        let (traf_start, traf_payload, traf_size, _) = *traf;
        let traf_end = traf_start + traf_size;
        let traf_children = parse_boxes(&moof_buf, traf_payload, traf_end);
        let Some(tfhd) = find_child(&traf_children, b"tfhd") else { continue };
        let (_, tp, _tsz, _) = *tfhd;
        let flags = be_u32(&moof_buf, tp).unwrap_or(0) & 0x00ff_ffff;
        let track_id = be_u32(&moof_buf, tp + 4).unwrap_or(0);
        if audio.track_id != 0 && track_id != audio.track_id {
            continue;
        }
        let mut off = tp + 8;
        let mut base_abs = moof.start;
        if flags & 0x1 != 0 {
            base_abs = be_u64(&moof_buf, off).unwrap_or(moof.start);
            off += 8;
        }
        if flags & 0x2 != 0 {
            off += 4;
        }
        let mut default_size = 0u32;
        if flags & 0x8 != 0 {
            off += 4;
        }
        if flags & 0x10 != 0 {
            default_size = be_u32(&moof_buf, off).unwrap_or(0);
        }

        let mut cursor: Option<i64> = None;
        for trun in traf_children.iter().filter(|c| &c.3 == b"trun") {
            let (_, rp, rsz, _) = *trun;
            let rend = rp + rsz;
            let rflags = be_u32(&moof_buf, rp).unwrap_or(0) & 0x00ff_ffff;
            let count = be_u32(&moof_buf, rp + 4).unwrap_or(0);
            let mut ro = rp + 8;
            let data_offset = if rflags & 0x1 != 0 {
                let v = be_u32(&moof_buf, ro).unwrap_or(0) as i32;
                ro += 4;
                Some(v)
            } else {
                None
            };
            if rflags & 0x4 != 0 {
                ro += 4;
            }
            // 之后的按样本字段由循环内逐项消费：duration(0x100)、size(0x200)、
            // flags(0x400)、composition_time_offset(0x800)。
            let mut sizes = Vec::with_capacity(count as usize);
            for _ in 0..count {
                if ro > rend {
                    break;
                }
                if rflags & 0x100 != 0 {
                    ro += 4;
                }
                let size = if rflags & 0x200 != 0 {
                    let v = be_u32(&moof_buf, ro).unwrap_or(0);
                    ro += 4;
                    v
                } else {
                    default_size
                };
                if rflags & 0x400 != 0 {
                    ro += 4;
                }
                if rflags & 0x800 != 0 {
                    ro += 4;
                }
                sizes.push(size);
            }
            let start = match data_offset {
                Some(v) => base_abs as i64 + v as i64,
                None => cursor.unwrap_or(base_abs as i64),
            };
            let mut pos = start.max(0) as u64;
            for size in sizes {
                if size > 0 {
                    copy_range(src, out, pos, size as u64)?;
                    total += size as u64;
                    pos += size as u64;
                }
            }
            cursor = Some(pos as i64);
        }
    }
    Ok(total)
}

fn extract_table_samples<R: Read + Seek, W: Write>(
    src: &mut R,
    out: &mut W,
    audio: &AudioStbl,
) -> Result<u64, AppError> {
    if audio.stco.is_empty() || audio.stsc.is_empty() {
        return Ok(0);
    }
    let mut total = 0u64;
    let mut sample_idx = 0usize;
    for (chunk_idx0, chunk_offset) in audio.stco.iter().enumerate() {
        let chunk_num = chunk_idx0 as u32 + 1;
        let mut samples_per_chunk = audio
            .stsc
            .iter()
            .rev()
            .find(|(first, _)| *first <= chunk_num)
            .map(|(_, n)| *n)
            .unwrap_or(0);
        let mut offset = *chunk_offset;
        while samples_per_chunk > 0 {
            let size = if audio.stsz_default != 0 {
                audio.stsz_default
            } else if sample_idx < audio.stsz_sizes.len() {
                audio.stsz_sizes[sample_idx]
            } else {
                0
            };
            if size == 0 || (audio.stsz_count != 0 && sample_idx as u32 >= audio.stsz_count) {
                break;
            }
            copy_range(src, out, offset, size as u64)?;
            total += size as u64;
            offset += size as u64;
            sample_idx += 1;
            samples_per_chunk -= 1;
        }
    }
    Ok(total)
}

/// 尝试从 fMP4 提取裸 FLAC 写到 out；不是 dfLa 容器返回 Ok(false)，不写任何内容。
pub fn try_extract_flac<R: Read + Seek, W: Write>(
    src: &mut R,
    out: &mut W,
) -> Result<bool, AppError> {
    let file_len = src.seek(SeekFrom::End(0))?;
    let mut moov: Option<BoxSpan> = None;
    let mut moofs: Vec<BoxSpan> = Vec::new();
    let mut pos = 0u64;
    while let Some(span) = read_box_header(src, pos, file_len)? {
        if &span.kind == b"moov" && moov.is_none() {
            moov = Some(span);
        } else if &span.kind == b"moof" {
            moofs.push(span);
        }
        pos = span.end();
        if pos >= file_len {
            break;
        }
    }
    let Some(moov) = moov else { return Ok(false) };
    let mut moov_buf = vec![0u8; moov.size as usize];
    src.seek(SeekFrom::Start(moov.start))?;
    src.read_exact(&mut moov_buf)?;
    let Some(audio) = parse_audio_stbl(&moov_buf, moov.hdr, moov_buf.len()) else {
        return Ok(false);
    };

    let mut out_work = Vec::new();
    let mut total = 0u64;
    for moof in &moofs {
        total += extract_fragment_samples(src, &mut out_work, *moof, &audio)?;
    }
    if total == 0 {
        out_work.clear();
        total = extract_table_samples(src, &mut out_work, &audio)?;
    }
    if total == 0 {
        return Err(AppError::new(ErrorCode::Other, "FLAC 无音频采样数据"));
    }
    out.write_all(b"fLaC")?;
    out.write_all(&audio.df_la_meta)?;
    out.write_all(&out_work)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn bx(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + payload.len());
        out.extend_from_slice(&((8 + payload.len()) as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(payload);
        out
    }

    fn synthetic_fmp4() -> Vec<u8> {
        let meta = {
            let mut m = vec![0x80, 0x00, 0x00, 0x22];
            m.extend_from_slice(&[0u8; 34]);
            m
        };
        let df_la = bx(b"dfLa", &{ let mut p = vec![0, 0, 0, 0]; p.extend_from_slice(&meta); p });
        let sample_entry = bx(b"fLaC", &{
            let mut p = vec![0u8; 6];
            p.extend_from_slice(&[0, 1]);
            p.extend_from_slice(&df_la);
            p
        });
        let stsd = bx(b"stsd", &{
            let mut p = vec![0, 0, 0, 0, 0, 0, 0, 1];
            p.extend_from_slice(&sample_entry);
            p
        });
        let stts = bx(b"stts", &[0, 0, 0, 0, 0, 0, 0, 0]);
        let stsc = bx(b"stsc", &[0, 0, 0, 0, 0, 0, 0, 0]);
        let stsz = bx(b"stsz", &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let stco = bx(b"stco", &[0, 0, 0, 0, 0, 0, 0, 0]);
        let mut stbl_payload = Vec::new();
        stbl_payload.extend_from_slice(&stsd);
        stbl_payload.extend_from_slice(&stts);
        stbl_payload.extend_from_slice(&stsc);
        stbl_payload.extend_from_slice(&stsz);
        stbl_payload.extend_from_slice(&stco);
        let stbl = bx(b"stbl", &stbl_payload);
        let minf = bx(b"minf", &{
            let mut p = bx(b"smhd", &[0, 0, 0, 0, 0, 0, 0, 0]);
            p.extend_from_slice(&stbl);
            p
        });
        let mdia = bx(b"mdia", &minf);
        let tkhd = bx(b"tkhd", &{
            let mut p = vec![0, 0, 0, 0];
            p.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
            p.extend_from_slice(&[0, 0, 0, 1]); // creation/modification/track_id
            p
        });
        let mut trak_payload = Vec::new();
        trak_payload.extend_from_slice(&tkhd);
        trak_payload.extend_from_slice(&mdia);
        let trak = bx(b"trak", &trak_payload);
        let moov = bx(b"moov", &trak);

        let tfhd = bx(b"tfhd", &{
            let mut p = vec![0, 2, 0, 0]; // flags 0x020000 default-base-is-moof
            p.extend_from_slice(&[0, 0, 0, 1]); // track_id
            p
        });
        let trun = bx(b"trun", &{
            let mut p = vec![0, 0, 2, 1]; // flags data-offset + sample-size
            p.extend_from_slice(&[0, 0, 0, 2]); // sample_count
            p.extend_from_slice(&[0, 0, 0, 0]); // data_offset placeholder
            p.extend_from_slice(&[0, 0, 0, 3]);
            p.extend_from_slice(&[0, 0, 0, 5]);
            p
        });
        let mut traf_payload = Vec::new();
        traf_payload.extend_from_slice(&tfhd);
        traf_payload.extend_from_slice(&trun);
        let traf = bx(b"traf", &traf_payload);
        let mfhd = bx(b"mfhd", &[0, 0, 0, 0, 0, 0, 0, 1]);
        let mut moof_payload = mfhd;
        moof_payload.extend_from_slice(&traf);
        let mut moof = bx(b"moof", &moof_payload);
        let mdat_payload = vec![1u8, 2, 3, 4, 5, 6, 7, 8];
        let mdat = bx(b"mdat", &mdat_payload);
        let data_offset = (moof.len() + 8) as i32;
        let len = moof.len();
        let trun_off = {
            // find trun within moof and patch its data_offset field
            let needle = b"trun";
            let pos = moof.windows(4).position(|w| w == needle).expect("trun");
            // box header starts at pos-4; payload starts at pos+4; fullbox(4)+count(4) => offset at pos+12
            pos + 4 + 8
        };
        moof[trun_off..trun_off + 4].copy_from_slice(&data_offset.to_be_bytes());
        let mut out = Vec::new();
        out.extend_from_slice(&moov);
        out.extend_from_slice(&moof);
        out.extend_from_slice(&mdat);
        let _ = len;
        out
    }

    #[test]
    fn dfla_plus_mdat_samples_concatenate_to_raw_flac() {
        let data = synthetic_fmp4();
        let mut src = Cursor::new(data);
        let mut out = Vec::new();
        let ok = try_extract_flac(&mut src, &mut out).expect("ok");
        assert!(ok);
        assert!(out.starts_with(b"fLaC"));
        assert_eq!(&out[4..8], &[0x80, 0x00, 0x00, 0x22]);
        assert_eq!(&out[out.len() - 8..], &[1, 2, 3, 4, 5, 6, 7, 8]);
        let flac_meta_len = 38;
        assert_eq!(out.len(), 4 + flac_meta_len + 8);
    }

    #[test]
    fn non_dfla_mp4_returns_false() {
        let mut data = Vec::new();
        data.extend_from_slice(&bx(b"ftyp", b"isom"));
        data.extend_from_slice(&bx(b"moov", &bx(b"trak", &[])));
        let mut src = Cursor::new(data);
        let mut out = Vec::new();
        assert!(!try_extract_flac(&mut src, &mut out).expect("ok"));
        assert!(out.is_empty());
    }
}
