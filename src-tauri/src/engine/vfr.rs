use crate::engine::{EngineError, EngineResult};
use std::path::Path;

/// Losslessly re-stamp a single-video-track MP4 container's presentation timestamps (PTS/DTS)
/// to match an exact `pts_90k` table (timescale 90,000 Hz) with ZERO video re-encoding.
///
/// Works for both `bf=0` (no `ctts`) and B-frame (`ctts` present) H.264/HEVC streams:
/// 1. Reads existing `stts` (decode durations) and `ctts` (composition offsets) from `moov/trak/mdia/minf/stbl`.
/// 2. Determines each decode-order sample's presentation rank `rank[i]` by sorting `old_pts[i] = old_dts[i] + old_cts[i]`.
/// 3. Assigns `new_pts[i] = target_pts_90k[rank[i]]` and `new_dts[i] = target_pts_90k[i] - shift`,
///    where `shift = max(0, max_j(target_pts_90k[j] - target_pts_90k[rank[j]]))`, guaranteeing
///    `new_dts[i] <= new_pts[i]` (unsigned v0 `ctts`), strictly monotonic `new_dts`, and exact
///    presentation alignment via `edts/elst (media_time = shift)`.
/// 4. Rebuilds `stts`, `ctts`, `edts`, updates `mdhd`/`tkhd`/`mvhd` durations, and adjusts
///    `stco`/`co64` chunk offsets if `moov` appears before `mdat`.
pub fn restamp_mp4_vfr(
    input_mp4: &Path,
    output_mp4: &Path,
    target_pts_90k: &[i64],
) -> EngineResult<()> {
    if target_pts_90k.is_empty() {
        return Err(EngineError::InvalidPlan(
            "Empty target_pts_90k for VFR restamp".to_string(),
        ));
    }

    let data = std::fs::read(input_mp4)?;
    let rewritten = restamp_mp4_bytes(&data, target_pts_90k)?;
    std::fs::write(output_mp4, rewritten)?;
    Ok(())
}

#[derive(Debug, Clone)]
struct Mp4Box {
    fourcc: [u8; 4],
    payload: Vec<u8>,
}

fn read_u32(b: &[u8], off: usize) -> u32 {
    u32::from_be_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn read_u64(b: &[u8], off: usize) -> u64 {
    u64::from_be_bytes([
        b[off],
        b[off + 1],
        b[off + 2],
        b[off + 3],
        b[off + 4],
        b[off + 5],
        b[off + 6],
        b[off + 7],
    ])
}

fn parse_children(buf: &[u8]) -> EngineResult<Vec<Mp4Box>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos + 8 <= buf.len() {
        let size32 = read_u32(buf, pos) as usize;
        let fourcc: [u8; 4] = buf[pos + 4..pos + 8].try_into().unwrap();
        let (header_len, total_size) = if size32 == 1 {
            if pos + 16 > buf.len() {
                return Err(EngineError::IntegrityFailed(
                    "Truncated 64-bit MP4 box".to_string(),
                ));
            }
            (16usize, read_u64(buf, pos + 8) as usize)
        } else if size32 == 0 {
            (8usize, buf.len() - pos)
        } else {
            (8usize, size32)
        };
        if total_size < header_len || pos + total_size > buf.len() {
            return Err(EngineError::IntegrityFailed(format!(
                "Invalid MP4 box size {} at offset {}",
                total_size, pos
            )));
        }
        let payload = buf[pos + header_len..pos + total_size].to_vec();
        out.push(Mp4Box { fourcc, payload });
        pos += total_size;
    }
    Ok(out)
}

fn serialize_box(b: &Mp4Box) -> Vec<u8> {
    let total = 8u64 + b.payload.len() as u64;
    if total <= u32::MAX as u64 {
        let mut out = Vec::with_capacity(total as usize);
        out.extend_from_slice(&(total as u32).to_be_bytes());
        out.extend_from_slice(&b.fourcc);
        out.extend_from_slice(&b.payload);
        out
    } else {
        let total64 = 16u64 + b.payload.len() as u64;
        let mut out = Vec::with_capacity(total64 as usize);
        out.extend_from_slice(&1u32.to_be_bytes());
        out.extend_from_slice(&b.fourcc);
        out.extend_from_slice(&total64.to_be_bytes());
        out.extend_from_slice(&b.payload);
        out
    }
}

fn serialize_children(boxes: &[Mp4Box]) -> Vec<u8> {
    let mut out = Vec::new();
    for b in boxes {
        out.extend_from_slice(&serialize_box(b));
    }
    out
}

fn parse_stts(payload: &[u8]) -> EngineResult<Vec<i64>> {
    if payload.len() < 8 {
        return Err(EngineError::IntegrityFailed("Truncated stts box".to_string()));
    }
    let entry_count = read_u32(payload, 4) as usize;
    let mut dts = Vec::new();
    let mut cur = 0i64;
    let mut off = 8;
    for _ in 0..entry_count {
        if off + 8 > payload.len() {
            break;
        }
        let count = read_u32(payload, off);
        let delta = read_u32(payload, off + 4) as i64;
        for _ in 0..count {
            dts.push(cur);
            cur += delta;
        }
        off += 8;
    }
    Ok(dts)
}

fn parse_ctts(payload: &[u8]) -> EngineResult<Vec<i64>> {
    if payload.len() < 8 {
        return Err(EngineError::IntegrityFailed("Truncated ctts box".to_string()));
    }
    let version = payload[0];
    let entry_count = read_u32(payload, 4) as usize;
    let mut offsets = Vec::new();
    let mut off = 8;
    for _ in 0..entry_count {
        if off + 8 > payload.len() {
            break;
        }
        let count = read_u32(payload, off);
        let val = if version == 1 {
            i32::from_be_bytes([
                payload[off + 4],
                payload[off + 5],
                payload[off + 6],
                payload[off + 7],
            ]) as i64
        } else {
            read_u32(payload, off + 4) as i64
        };
        for _ in 0..count {
            offsets.push(val);
        }
        off += 8;
    }
    Ok(offsets)
}

fn build_stts(deltas: &[u32]) -> Mp4Box {
    // Run-length encode consecutive identical deltas
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for &d in deltas {
        if let Some(last) = runs.last_mut() {
            if last.1 == d {
                last.0 += 1;
                continue;
            }
        }
        runs.push((1, d));
    }
    let mut payload = Vec::with_capacity(8 + runs.len() * 8);
    payload.extend_from_slice(&0u32.to_be_bytes()); // version + flags
    payload.extend_from_slice(&(runs.len() as u32).to_be_bytes());
    for (cnt, delta) in runs {
        payload.extend_from_slice(&cnt.to_be_bytes());
        payload.extend_from_slice(&delta.to_be_bytes());
    }
    Mp4Box {
        fourcc: *b"stts",
        payload,
    }
}

fn build_ctts_v0(offsets: &[u32]) -> Mp4Box {
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for &o in offsets {
        if let Some(last) = runs.last_mut() {
            if last.1 == o {
                last.0 += 1;
                continue;
            }
        }
        runs.push((1, o));
    }
    let mut payload = Vec::with_capacity(8 + runs.len() * 8);
    payload.extend_from_slice(&0u32.to_be_bytes()); // version=0, flags=0
    payload.extend_from_slice(&(runs.len() as u32).to_be_bytes());
    for (cnt, off) in runs {
        payload.extend_from_slice(&cnt.to_be_bytes());
        payload.extend_from_slice(&off.to_be_bytes());
    }
    Mp4Box {
        fourcc: *b"ctts",
        payload,
    }
}

fn build_edts(segment_duration_mvhd: u64, media_time_90k: i64) -> Mp4Box {
    let mut elst = Vec::with_capacity(28);
    elst.extend_from_slice(&0x0100_0000u32.to_be_bytes()); // version 1
    elst.extend_from_slice(&1u32.to_be_bytes()); // entry_count = 1
    elst.extend_from_slice(&segment_duration_mvhd.to_be_bytes());
    elst.extend_from_slice(&media_time_90k.to_be_bytes());
    elst.extend_from_slice(&1i16.to_be_bytes()); // media_rate_integer = 1
    elst.extend_from_slice(&0i16.to_be_bytes()); // media_rate_fraction = 0
    let elst_box = Mp4Box {
        fourcc: *b"elst",
        payload: elst,
    };
    Mp4Box {
        fourcc: *b"edts",
        payload: serialize_box(&elst_box),
    }
}

fn read_mvhd_timescale(payload: &[u8]) -> u32 {
    if payload.len() < 16 {
        return 1000;
    }
    let version = payload[0];
    if version == 1 && payload.len() >= 24 {
        read_u32(payload, 20)
    } else {
        read_u32(payload, 12)
    }
}

fn update_mvhd_duration(payload: &mut Vec<u8>, new_dur: u64) {
    if payload.len() < 20 {
        return;
    }
    let version = payload[0];
    if version == 1 && payload.len() >= 32 {
        payload[24..32].copy_from_slice(&new_dur.to_be_bytes());
    } else if version == 0 && payload.len() >= 20 {
        payload[16..20].copy_from_slice(&(new_dur as u32).to_be_bytes());
    }
}

fn update_tkhd_duration(payload: &mut Vec<u8>, new_dur: u64) {
    if payload.len() < 24 {
        return;
    }
    let version = payload[0];
    if version == 1 && payload.len() >= 36 {
        payload[28..36].copy_from_slice(&new_dur.to_be_bytes());
    } else if version == 0 && payload.len() >= 24 {
        payload[20..24].copy_from_slice(&(new_dur as u32).to_be_bytes());
    }
}

fn update_mdhd_timescale_and_duration(payload: &mut Vec<u8>, timescale: u32, new_dur: u64) {
    if payload.len() < 20 {
        return;
    }
    let version = payload[0];
    if version == 1 && payload.len() >= 32 {
        payload[20..24].copy_from_slice(&timescale.to_be_bytes());
        payload[24..32].copy_from_slice(&new_dur.to_be_bytes());
    } else if version == 0 && payload.len() >= 20 {
        payload[12..16].copy_from_slice(&timescale.to_be_bytes());
        payload[16..20].copy_from_slice(&(new_dur as u32).to_be_bytes());
    }
}

fn shift_chunk_offsets(stbl_children: &mut [Mp4Box], delta: i64) {
    if delta == 0 {
        return;
    }
    for b in stbl_children.iter_mut() {
        if &b.fourcc == b"stco" && b.payload.len() >= 8 {
            let count = read_u32(&b.payload, 4) as usize;
            for i in 0..count {
                let off = 8 + i * 4;
                if off + 4 <= b.payload.len() {
                    let old = read_u32(&b.payload, off) as i64;
                    let new_v = (old + delta).max(0) as u32;
                    b.payload[off..off + 4].copy_from_slice(&new_v.to_be_bytes());
                }
            }
        } else if &b.fourcc == b"co64" && b.payload.len() >= 8 {
            let count = read_u32(&b.payload, 4) as usize;
            for i in 0..count {
                let off = 8 + i * 8;
                if off + 8 <= b.payload.len() {
                    let old = read_u64(&b.payload, off) as i64;
                    let new_v = (old + delta).max(0) as u64;
                    b.payload[off..off + 8].copy_from_slice(&new_v.to_be_bytes());
                }
            }
        }
    }
}

fn is_video_trak(trak_children: &[Mp4Box]) -> bool {
    let Some(mdia) = trak_children.iter().find(|b| &b.fourcc == b"mdia") else {
        return false;
    };
    let Ok(mdia_children) = parse_children(&mdia.payload) else {
        return false;
    };
    let Some(hdlr) = mdia_children.iter().find(|b| &b.fourcc == b"hdlr") else {
        return false;
    };
    hdlr.payload.len() >= 12 && &hdlr.payload[8..12] == b"vide"
}

fn restamp_mp4_bytes(data: &[u8], target_pts_90k: &[i64]) -> EngineResult<Vec<u8>> {
    let mut top_boxes = parse_children(data)?;
    let moov_idx = top_boxes
        .iter()
        .position(|b| &b.fourcc == b"moov")
        .ok_or_else(|| EngineError::IntegrityFailed("MP4 missing moov box".to_string()))?;
    let mdat_idx = top_boxes
        .iter()
        .position(|b| &b.fourcc == b"mdat")
        .unwrap_or(usize::MAX);

    let old_moov_size = serialize_box(&top_boxes[moov_idx]).len() as i64;
    let mut moov_children = parse_children(&top_boxes[moov_idx].payload)?;

    let mvhd_timescale = moov_children
        .iter()
        .find(|b| &b.fourcc == b"mvhd")
        .map(|b| read_mvhd_timescale(&b.payload))
        .unwrap_or(1000)
        .max(1);

    let n = target_pts_90k.len();
    let last_delta = if n >= 2 {
        (target_pts_90k[n - 1] - target_pts_90k[n - 2]).max(1)
    } else {
        3000
    };
    let total_dur_90k = ((target_pts_90k[n - 1] - target_pts_90k[0]) + last_delta).max(1) as u64;
    let total_dur_mvhd =
        ((total_dur_90k as f64 * mvhd_timescale as f64) / 90_000.0).round() as u64;

    let mut found_video = false;
    for b in moov_children.iter_mut() {
        if &b.fourcc == b"mvhd" {
            update_mvhd_duration(&mut b.payload, total_dur_mvhd);
        } else if &b.fourcc == b"trak" {
            let mut trak_children = parse_children(&b.payload)?;
            if !is_video_trak(&trak_children) {
                continue;
            }
            found_video = true;

            // Update tkhd
            if let Some(tkhd) = trak_children.iter_mut().find(|x| &x.fourcc == b"tkhd") {
                update_tkhd_duration(&mut tkhd.payload, total_dur_mvhd);
            }

            // Rewrite mdia -> mdhd + minf -> stbl -> (stts, ctts)
            let mdia = trak_children
                .iter_mut()
                .find(|x| &x.fourcc == b"mdia")
                .ok_or_else(|| EngineError::IntegrityFailed("Missing mdia".to_string()))?;
            let mut mdia_children = parse_children(&mdia.payload)?;

            if let Some(mdhd) = mdia_children.iter_mut().find(|x| &x.fourcc == b"mdhd") {
                update_mdhd_timescale_and_duration(&mut mdhd.payload, 90_000, total_dur_90k);
            }

            let minf = mdia_children
                .iter_mut()
                .find(|x| &x.fourcc == b"minf")
                .ok_or_else(|| EngineError::IntegrityFailed("Missing minf".to_string()))?;
            let mut minf_children = parse_children(&minf.payload)?;

            let stbl = minf_children
                .iter_mut()
                .find(|x| &x.fourcc == b"stbl")
                .ok_or_else(|| EngineError::IntegrityFailed("Missing stbl".to_string()))?;
            let mut stbl_children = parse_children(&stbl.payload)?;

            let old_dts = stbl_children
                .iter()
                .find(|x| &x.fourcc == b"stts")
                .map(|x| parse_stts(&x.payload))
                .transpose()?
                .ok_or_else(|| EngineError::IntegrityFailed("Missing stts".to_string()))?;

            if old_dts.len() != n {
                return Err(EngineError::IntegrityFailed(format!(
                    "VFR restamp frame count mismatch: mp4 has {} samples, target_pts_90k has {}",
                    old_dts.len(),
                    n
                )));
            }

            let old_cts = stbl_children
                .iter()
                .find(|x| &x.fourcc == b"ctts")
                .map(|x| parse_ctts(&x.payload))
                .transpose()?;

            let has_ctts = old_cts.is_some();
            let old_pts: Vec<i64> = match &old_cts {
                Some(cts) if cts.len() == n => old_dts
                    .iter()
                    .zip(cts.iter())
                    .map(|(d, c)| d + c)
                    .collect(),
                _ => old_dts.clone(),
            };

            // Determine presentation rank for each decode-order sample i
            let mut order: Vec<usize> = (0..n).collect();
            order.sort_by_key(|&i| (old_pts[i], i));
            let mut rank = vec![0usize; n];
            for (r, &sample_idx) in order.iter().enumerate() {
                rank[sample_idx] = r;
            }

            // Normalize target_pts_90k to start at 0
            let base = target_pts_90k[0];
            let p: Vec<i64> = target_pts_90k.iter().map(|&v| v - base).collect();

            // Compute minimum non-negative shift so `p[rank[i]] - p[i] + shift >= 0` for all i
            let mut shift = 0i64;
            for i in 0..n {
                let diff = p[i] - p[rank[i]];
                if diff > shift {
                    shift = diff;
                }
            }

            // Build stts deltas from p[i]
            let mut stts_deltas = Vec::with_capacity(n);
            for i in 0..n {
                let d = if i + 1 < n {
                    (p[i + 1] - p[i]).max(1) as u32
                } else {
                    last_delta.max(1) as u32
                };
                stts_deltas.push(d);
            }

            let new_stts = build_stts(&stts_deltas);
            stbl_children.retain(|x| &x.fourcc != b"stts" && &x.fourcc != b"ctts");
            stbl_children.push(new_stts);

            if has_ctts || shift > 0 {
                let ctts_offsets: Vec<u32> = (0..n)
                    .map(|i| (p[rank[i]] - p[i] + shift).max(0) as u32)
                    .collect();
                stbl_children.push(build_ctts_v0(&ctts_offsets));
            }

            stbl.payload = serialize_children(&stbl_children);
            minf.payload = serialize_children(&minf_children);
            mdia.payload = serialize_children(&mdia_children);

            // Replace/insert edts so media_time = shift aligns frame 0 to t=0.000
            trak_children.retain(|x| &x.fourcc != b"edts");
            if shift > 0 {
                trak_children.insert(1, build_edts(total_dur_mvhd, shift));
            }

            b.payload = serialize_children(&trak_children);
        }
    }

    if !found_video {
        return Err(EngineError::IntegrityFailed(
            "No video track found in MP4 for VFR restamp".to_string(),
        ));
    }

    top_boxes[moov_idx].payload = serialize_children(&moov_children);
    let new_moov_size = serialize_box(&top_boxes[moov_idx]).len() as i64;
    let moov_delta = new_moov_size - old_moov_size;

    // If moov appears before mdat (faststart), shift all stco/co64 chunk offsets by moov_delta
    if moov_idx < mdat_idx && moov_delta != 0 {
        let mut moov_children_2 = parse_children(&top_boxes[moov_idx].payload)?;
        for b in moov_children_2.iter_mut() {
            if &b.fourcc == b"trak" {
                let mut trak_children = parse_children(&b.payload)?;
                if let Some(mdia) = trak_children.iter_mut().find(|x| &x.fourcc == b"mdia") {
                    let mut mdia_children = parse_children(&mdia.payload)?;
                    if let Some(minf) = mdia_children.iter_mut().find(|x| &x.fourcc == b"minf") {
                        let mut minf_children = parse_children(&minf.payload)?;
                        if let Some(stbl) = minf_children.iter_mut().find(|x| &x.fourcc == b"stbl") {
                            let mut stbl_children = parse_children(&stbl.payload)?;
                            shift_chunk_offsets(&mut stbl_children, moov_delta);
                            stbl.payload = serialize_children(&stbl_children);
                        }
                        minf.payload = serialize_children(&minf_children);
                    }
                    mdia.payload = serialize_children(&mdia_children);
                }
                b.payload = serialize_children(&trak_children);
            }
        }
        top_boxes[moov_idx].payload = serialize_children(&moov_children_2);
    }

    Ok(serialize_children(&top_boxes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stts_and_ctts_roundtrip_run_length_encoding() {
        let deltas = vec![3750, 3750, 3000, 1500, 1500, 1500];
        let stts = build_stts(&deltas);
        let dts = parse_stts(&stts.payload).unwrap();
        assert_eq!(dts, vec![0, 3750, 7500, 10500, 12000, 13500]);

        let offsets = vec![3000, 9000, 0, 0];
        let ctts = build_ctts_v0(&offsets);
        let parsed = parse_ctts(&ctts.payload).unwrap();
        assert_eq!(parsed, vec![3000, 9000, 0, 0]);
    }
}
