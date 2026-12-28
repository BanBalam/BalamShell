//! Pure-Rust zero-dependency ZIP archive creator (Store + IEEE CRC32) and extractor
//! (Store + full RFC 1951 Deflate inflate) with strict anti-Zip-Slip and zip-bomb protection.
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

/// Hard cap on total uncompressed bytes extracted from one archive (4 GiB).
pub const MAX_EXTRACT_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// Hard cap on maximum files extracted from one archive.
pub const MAX_EXTRACT_ENTRIES: usize = 50_000;

/// Validates an untrusted ZIP entry path against Zip-Slip (path traversal, drive prefixes,
/// UNC paths, NUL/control bytes, and NTFS alternate data streams) and resolves it strictly under `dest_root`.
pub fn safe_extract_path(dest_root: &Path, raw_entry_name: &str) -> Result<PathBuf, String> {
    if raw_entry_name.is_empty() || raw_entry_name.len() > 1024 {
        return Err("invalid archive entry name length".into());
    }
    if raw_entry_name.chars().any(|c| c == '\0' || c.is_control()) {
        return Err("control character in archive entry name".into());
    }
    let norm = raw_entry_name.replace('\\', "/");
    if norm.starts_with('/') || norm.starts_with("//") {
        return Err("absolute path in archive entry".into());
    }
    let mut rel = PathBuf::new();
    for seg in norm.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." || seg.contains(':') {
            return Err(format!("unsafe path component in archive: {seg}"));
        }
        let seg_clean = seg.trim_end_matches(['.', ' ']);
        if seg_clean.is_empty() {
            return Err("invalid trailing dot/space component".into());
        }
        rel.push(seg);
    }
    if rel.as_os_str().is_empty() {
        return Err("empty resolved archive entry path".into());
    }
    for comp in rel.components() {
        if !matches!(comp, Component::Normal(_)) {
            return Err("non-normal path component in archive".into());
        }
    }
    Ok(dest_root.join(rel))
}

/// Standard IEEE 802.3 CRC32 (polynomial `0xEDB88320`).
pub fn crc32(data: &[u8]) -> u32 {
    crc32_update(0, data)
}

fn crc32_update(crc: u32, data: &[u8]) -> u32 {
    let mut c = !crc;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            let mask = (c & 1).wrapping_neg();
            c = (c >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !c
}

struct CdEntry {
    name: Vec<u8>,
    crc: u32,
    size: u32,
    local_offset: u32,
    is_dir: bool,
}

/// Compresses one or more files/folders into `dest_zip` (ZIP Store format, streaming with progress callback).
pub fn compress_paths<F>(sources: &[PathBuf], dest_zip: &Path, mut on_progress: F) -> io::Result<u64>
where
    F: FnMut(u64, u64),
{
    let mut items: Vec<(PathBuf, String, bool, u64)> = Vec::new();
    let mut total_bytes: u64 = 0;
    for src in sources {
        let base_name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "item".into());
        collect_sources(src, &base_name, &mut items, &mut total_bytes)?;
    }

    let mut out = File::create(dest_zip)?;
    let mut cd = Vec::with_capacity(items.len());
    let mut written_pos: u64 = 0;
    let mut processed_bytes: u64 = 0;
    let mut buf = vec![0u8; 64 * 1024];

    for (path, rel_name, is_dir, size) in items {
        let zip_name = if is_dir && !rel_name.ends_with('/') { format!("{rel_name}/") } else { rel_name };
        let name_bytes = zip_name.into_bytes();
        let local_offset = u32::try_from(written_pos).map_err(|_| io::Error::other("zip > 4GiB"))?;

        if is_dir {
            write_local_header(&mut out, &name_bytes, 0, 0, 0)?;
            written_pos += 30 + name_bytes.len() as u64;
            cd.push(CdEntry { name: name_bytes, crc: 0, size: 0, local_offset, is_dir: true });
            continue;
        }

        let size32 = u32::try_from(size).map_err(|_| io::Error::other("file > 4GiB"))?;
        // Compute CRC32 in streaming pass before writing header (keeps ZIP compatible with every unpacker without data descriptors).
        let mut crc = 0u32;
        {
            let mut f = File::open(&path)?;
            loop {
                let n = f.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                crc = crc32_update(crc, &buf[..n]);
            }
        }
        write_local_header(&mut out, &name_bytes, crc, size32, size32)?;
        written_pos += 30 + name_bytes.len() as u64;
        {
            let mut f = File::open(&path)?;
            loop {
                let n = f.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n])?;
                written_pos += n as u64;
                processed_bytes += n as u64;
                on_progress(processed_bytes, total_bytes.max(1));
            }
        }
        cd.push(CdEntry { name: name_bytes, crc, size: size32, local_offset, is_dir: false });
    }

    let cd_offset = u32::try_from(written_pos).map_err(|_| io::Error::other("zip > 4GiB"))?;
    let mut cd_size = 0u32;
    for e in &cd {
        write_cd_header(&mut out, e)?;
        cd_size = cd_size.saturating_add(46 + e.name.len() as u32);
    }
    let count = u16::try_from(cd.len()).map_err(|_| io::Error::other("too many entries"))?;
    write_eocd(&mut out, count, cd_size, cd_offset)?;
    out.flush()?;
    on_progress(total_bytes, total_bytes.max(1));
    Ok(processed_bytes)
}

fn collect_sources(path: &Path, prefix: &str, out: &mut Vec<(PathBuf, String, bool, u64)>, total: &mut u64) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        return Ok(());
    }
    if meta.is_dir() {
        out.push((path.to_path_buf(), prefix.to_string(), true, 0));
        for entry in fs::read_dir(path)?.flatten() {
            let child = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            collect_sources(&child, &format!("{prefix}/{name}"), out, total)?;
        }
    } else if meta.is_file() {
        let len = meta.len();
        *total = total.saturating_add(len);
        out.push((path.to_path_buf(), prefix.to_string(), false, len));
    }
    Ok(())
}

fn write_local_header(w: &mut impl Write, name: &[u8], crc: u32, comp: u32, uncomp: u32) -> io::Result<()> {
    w.write_all(&0x0403_4B50u32.to_le_bytes())?; // local header sig
    w.write_all(&20u16.to_le_bytes())?; // version needed 2.0
    w.write_all(&0x0800u16.to_le_bytes())?; // UTF-8 flag
    w.write_all(&0u16.to_le_bytes())?; // method 0 (Store)
    w.write_all(&0u16.to_le_bytes())?; // mod time
    w.write_all(&0u16.to_le_bytes())?; // mod date
    w.write_all(&crc.to_le_bytes())?;
    w.write_all(&comp.to_le_bytes())?;
    w.write_all(&uncomp.to_le_bytes())?;
    w.write_all(&(name.len() as u16).to_le_bytes())?;
    w.write_all(&0u16.to_le_bytes())?; // extra len
    w.write_all(name)
}

fn write_cd_header(w: &mut impl Write, e: &CdEntry) -> io::Result<()> {
    w.write_all(&0x0201_4B50u32.to_le_bytes())?; // CD sig
    w.write_all(&20u16.to_le_bytes())?; // version made by
    w.write_all(&20u16.to_le_bytes())?; // version needed
    w.write_all(&0x0800u16.to_le_bytes())?; // UTF-8 flag
    w.write_all(&0u16.to_le_bytes())?; // method Store
    w.write_all(&0u16.to_le_bytes())?;
    w.write_all(&0u16.to_le_bytes())?;
    w.write_all(&e.crc.to_le_bytes())?;
    w.write_all(&e.size.to_le_bytes())?;
    w.write_all(&e.size.to_le_bytes())?;
    w.write_all(&(e.name.len() as u16).to_le_bytes())?;
    w.write_all(&0u16.to_le_bytes())?; // extra
    w.write_all(&0u16.to_le_bytes())?; // comment
    w.write_all(&0u16.to_le_bytes())?; // disk
    w.write_all(&0u16.to_le_bytes())?; // internal attrs
    let ext_attrs: u32 = if e.is_dir { 0x10 } else { 0x20 };
    w.write_all(&ext_attrs.to_le_bytes())?;
    w.write_all(&e.local_offset.to_le_bytes())?;
    w.write_all(&e.name)
}

fn write_eocd(w: &mut impl Write, count: u16, cd_size: u32, cd_offset: u32) -> io::Result<()> {
    w.write_all(&0x0605_4B50u32.to_le_bytes())?;
    w.write_all(&0u16.to_le_bytes())?;
    w.write_all(&0u16.to_le_bytes())?;
    w.write_all(&count.to_le_bytes())?;
    w.write_all(&count.to_le_bytes())?;
    w.write_all(&cd_size.to_le_bytes())?;
    w.write_all(&cd_offset.to_le_bytes())?;
    w.write_all(&0u16.to_le_bytes())
}

/// Extracts a ZIP archive from an in-memory buffer into `(entry_name, bytes)` pairs,
/// enforcing anti-Zip-Slip validation, CRC32 verification, and zip-bomb caps (`MAX_EXTRACT_BYTES`).
pub fn read_zip_bytes(data: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let eocd_pos = find_eocd(data).ok_or_else(|| "missing ZIP EOCD signature".to_string())?;
    let total_entries = read_u16(data, eocd_pos + 10) as usize;
    if total_entries > MAX_EXTRACT_ENTRIES {
        return Err("archive exceeds maximum entry count".into());
    }
    let cd_size = read_u32(data, eocd_pos + 12) as usize;
    let cd_off = read_u32(data, eocd_pos + 16) as usize;
    if cd_off.checked_add(cd_size).is_none_or(|end| end > data.len()) {
        return Err("central directory out of bounds".into());
    }

    let mut pos = cd_off;
    let mut total_uncomp: u64 = 0;
    let mut out = Vec::with_capacity(total_entries);
    let dummy_root = Path::new("root");

    for _ in 0..total_entries {
        if pos + 46 > cd_off + cd_size || read_u32(data, pos) != 0x0201_4B50 {
            return Err("corrupt central directory entry".into());
        }
        let method = read_u16(data, pos + 10);
        let expected_crc = read_u32(data, pos + 16);
        let comp_size = read_u32(data, pos + 20) as usize;
        let uncomp_size = read_u32(data, pos + 24) as u64;
        let name_len = read_u16(data, pos + 28) as usize;
        let extra_len = read_u16(data, pos + 30) as usize;
        let comment_len = read_u16(data, pos + 32) as usize;
        let local_off = read_u32(data, pos + 42) as usize;
        let name_end = pos + 46 + name_len;
        if name_end + extra_len + comment_len > cd_off + cd_size {
            return Err("central directory entry overflows bounds".into());
        }
        let name = String::from_utf8_lossy(&data[pos + 46..name_end]).into_owned();
        pos = name_end + extra_len + comment_len;

        // Enforce strict anti-Zip-Slip validation even for in-memory extraction.
        let _ = safe_extract_path(dummy_root, &name)?;
        if name.ends_with('/') || name.ends_with('\\') {
            continue;
        }
        total_uncomp = total_uncomp.saturating_add(uncomp_size);
        if total_uncomp > MAX_EXTRACT_BYTES {
            return Err("archive exceeds maximum extraction size".into());
        }
        if local_off + 30 > data.len() || read_u32(data, local_off) != 0x0403_4B50 {
            return Err("corrupt local file header".into());
        }
        let l_name_len = read_u16(data, local_off + 26) as usize;
        let l_extra_len = read_u16(data, local_off + 28) as usize;
        let payload_start = local_off + 30 + l_name_len + l_extra_len;
        let payload_end = payload_start.checked_add(comp_size).ok_or("overflow")?;
        if payload_end > data.len() {
            return Err("compressed payload out of bounds".into());
        }
        let payload = &data[payload_start..payload_end];
        let raw = match method {
            0 => payload.to_vec(),
            8 => inflate_raw(payload, uncomp_size.min(MAX_EXTRACT_BYTES) as usize)?,
            m => return Err(format!("unsupported ZIP compression method {m}")),
        };
        if crc32(&raw) != expected_crc {
            return Err(format!("CRC32 mismatch for {name}"));
        }
        out.push((name, raw));
    }
    Ok(out)
}

/// Extracts a ZIP archive (Store or Deflate) safely into `dest_dir`, blocking Zip-Slip and zip bombs.
pub fn extract_zip<F>(zip_path: &Path, dest_dir: &Path, mut on_progress: F) -> Result<usize, String>
where
    F: FnMut(u64, u64),
{
    let data = fs::read(zip_path).map_err(|e| format!("read zip: {e}"))?;
    let eocd_pos = find_eocd(&data).ok_or_else(|| "missing ZIP EOCD signature".to_string())?;
    let total_entries = read_u16(&data, eocd_pos + 10) as usize;
    if total_entries > MAX_EXTRACT_ENTRIES {
        return Err("archive exceeds maximum entry count".into());
    }
    let cd_size = read_u32(&data, eocd_pos + 12) as usize;
    let cd_off = read_u32(&data, eocd_pos + 16) as usize;
    if cd_off.checked_add(cd_size).is_none_or(|end| end > data.len()) {
        return Err("central directory out of bounds".into());
    }

    // First pass: sum expected uncompressed bytes and validate structure.
    let mut parsed = Vec::with_capacity(total_entries);
    let mut pos = cd_off;
    let mut total_uncomp: u64 = 0;
    for _ in 0..total_entries {
        if pos + 46 > cd_off + cd_size || read_u32(&data, pos) != 0x0201_4B50 {
            return Err("corrupt central directory entry".into());
        }
        let method = read_u16(&data, pos + 10);
        let crc = read_u32(&data, pos + 16);
        let comp_size = read_u32(&data, pos + 20) as usize;
        let uncomp_size = read_u32(&data, pos + 24) as u64;
        let name_len = read_u16(&data, pos + 28) as usize;
        let extra_len = read_u16(&data, pos + 30) as usize;
        let comment_len = read_u16(&data, pos + 32) as usize;
        let local_off = read_u32(&data, pos + 42) as usize;
        let name_end = pos + 46 + name_len;
        if name_end + extra_len + comment_len > cd_off + cd_size {
            return Err("central directory entry overflows bounds".into());
        }
        let name = String::from_utf8_lossy(&data[pos + 46..name_end]).into_owned();
        total_uncomp = total_uncomp.saturating_add(uncomp_size);
        if total_uncomp > MAX_EXTRACT_BYTES {
            return Err("archive exceeds maximum extraction size".into());
        }
        parsed.push((name, method, crc, comp_size, uncomp_size, local_off));
        pos = name_end + extra_len + comment_len;
    }

    fs::create_dir_all(dest_dir).map_err(|e| format!("create dest dir: {e}"))?;
    let mut extracted = 0usize;
    let mut done_bytes = 0u64;

    for (name, method, expected_crc, comp_size, uncomp_size, local_off) in parsed {
        let is_dir = name.ends_with('/') || name.ends_with('\\');
        let target = safe_extract_path(dest_dir, &name)?;
        if is_dir {
            fs::create_dir_all(&target).map_err(|e| format!("mkdir: {e}"))?;
            extracted += 1;
            continue;
        }
        if local_off + 30 > data.len() || read_u32(&data, local_off) != 0x0403_4B50 {
            return Err("corrupt local file header".into());
        }
        let l_name_len = read_u16(&data, local_off + 26) as usize;
        let l_extra_len = read_u16(&data, local_off + 28) as usize;
        let payload_start = local_off + 30 + l_name_len + l_extra_len;
        let payload_end = payload_start.checked_add(comp_size).ok_or("overflow")?;
        if payload_end > data.len() {
            return Err("compressed payload out of bounds".into());
        }
        let payload = &data[payload_start..payload_end];
        let raw = match method {
            0 => payload.to_vec(),
            8 => inflate_raw(payload, uncomp_size.min(MAX_EXTRACT_BYTES) as usize)?,
            m => return Err(format!("unsupported ZIP compression method {m}")),
        };
        if crc32(&raw) != expected_crc {
            return Err(format!("CRC32 mismatch for {name}"));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir parent: {e}"))?;
        }
        fs::write(&target, &raw).map_err(|e| format!("write file: {e}"))?;
        done_bytes = done_bytes.saturating_add(raw.len() as u64);
        on_progress(done_bytes, total_uncomp.max(1));
        extracted += 1;
    }
    on_progress(total_uncomp, total_uncomp.max(1));
    Ok(extracted)
}

fn find_eocd(data: &[u8]) -> Option<usize> {
    if data.len() < 22 {
        return None;
    }
    let min_pos = data.len().saturating_sub(65_557);
    (min_pos..=data.len() - 22).rev().find(|&i| read_u32(data, i) == 0x0605_4B50)
}

fn read_u16(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn read_u32(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

// --- Pure-Rust RFC 1951 raw Deflate inflater (supports uncompressed, fixed Huffman, and dynamic Huffman blocks) ---

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u32,
    cnt: u32,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0, buf: 0, cnt: 0 }
    }
    fn need(&mut self, n: u32) -> Result<(), String> {
        while self.cnt < n {
            if self.pos >= self.data.len() {
                return Err("unexpected end of deflate stream".into());
            }
            self.buf |= (self.data[self.pos] as u32) << self.cnt;
            self.pos += 1;
            self.cnt += 8;
        }
        Ok(())
    }
    fn take(&mut self, n: u32) -> Result<u32, String> {
        if n == 0 {
            return Ok(0);
        }
        self.need(n)?;
        let val = self.buf & ((1u32 << n) - 1);
        self.buf >>= n;
        self.cnt -= n;
        Ok(val)
    }
    fn align_byte(&mut self) {
        let drop = self.cnt & 7;
        self.buf >>= drop;
        self.cnt -= drop;
    }
    fn read_bytes(&mut self, n: usize) -> Result<&'a [u8], String> {
        self.align_byte();
        while self.cnt >= 8 {
            self.cnt -= 8;
            self.pos -= 1;
        }
        self.buf = 0;
        let end = self.pos.checked_add(n).ok_or("overflow")?;
        if end > self.data.len() {
            return Err("stored block out of bounds".into());
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }
}

struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    fn build(lengths: &[u8]) -> Result<Self, String> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            if l as usize >= counts.len() {
                return Err("invalid Huffman code length".into());
            }
            if l > 0 {
                counts[l as usize] += 1;
            }
        }
        let mut offsets = [0u16; 16];
        let mut total = 0u16;
        for bits in 1..16 {
            offsets[bits] = total;
            total = total.saturating_add(counts[bits]);
        }
        let mut symbols = vec![0u16; total as usize];
        for (sym, &l) in lengths.iter().enumerate() {
            if l > 0 {
                let idx = offsets[l as usize] as usize;
                symbols[idx] = sym as u16;
                offsets[l as usize] += 1;
            }
        }
        Ok(Self { counts, symbols })
    }

    fn decode(&self, bits: &mut Bits<'_>) -> Result<u16, String> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0i32;
        for len in 1..16 {
            code |= bits.take(1)? as i32;
            let count = self.counts[len] as i32;
            if code - count < first {
                let pos = (index + (code - first)) as usize;
                return self.symbols.get(pos).copied().ok_or_else(|| "invalid Huffman symbol".into());
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("Huffman decode overflow".into())
    }
}

pub fn inflate_raw(input: &[u8], hint_len: usize) -> Result<Vec<u8>, String> {
    const LEN_BASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
    const LEN_EXTRA: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
    const DIST_BASE: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
    const DIST_EXTRA: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

    let mut bits = Bits::new(input);
    let mut out = Vec::with_capacity(hint_len.min(8 * 1024 * 1024));

    loop {
        let bfinal = bits.take(1)?;
        let btype = bits.take(2)?;
        match btype {
            0 => {
                let hdr = bits.read_bytes(4)?;
                let len = u16::from_le_bytes([hdr[0], hdr[1]]);
                let nlen = u16::from_le_bytes([hdr[2], hdr[3]]);
                if len != !nlen {
                    return Err("invalid stored deflate block length".into());
                }
                let raw = bits.read_bytes(len as usize)?;
                if out.len() as u64 + raw.len() as u64 > MAX_EXTRACT_BYTES {
                    return Err("deflate output exceeds safety cap".into());
                }
                out.extend_from_slice(raw);
            }
            1 | 2 => {
                let (lit_tree, dist_tree) = if btype == 1 {
                    let mut ll = [0u8; 288];
                    ll[..144].fill(8);
                    ll[144..256].fill(9);
                    ll[256..280].fill(7);
                    ll[280..288].fill(8);
                    let dl = [5u8; 32];
                    (Huffman::build(&ll)?, Huffman::build(&dl)?)
                } else {
                    let hlit = bits.take(5)? as usize + 257;
                    let hdist = bits.take(5)? as usize + 1;
                    let hclen = bits.take(4)? as usize + 4;
                    let mut cl_lens = [0u8; 19];
                    for i in 0..hclen {
                        cl_lens[ORDER[i]] = bits.take(3)? as u8;
                    }
                    let cl_tree = Huffman::build(&cl_lens)?;
                    let mut lens = Vec::with_capacity(hlit + hdist);
                    while lens.len() < hlit + hdist {
                        let sym = cl_tree.decode(&mut bits)?;
                        match sym {
                            0..=15 => lens.push(sym as u8),
                            16 => {
                                let prev = *lens.last().ok_or("repeat without previous length")?;
                                let rep = bits.take(2)? as usize + 3;
                                lens.extend(std::iter::repeat_n(prev, rep));
                            }
                            17 => {
                                let rep = bits.take(3)? as usize + 3;
                                lens.extend(std::iter::repeat_n(0u8, rep));
                            }
                            18 => {
                                let rep = bits.take(7)? as usize + 11;
                                lens.extend(std::iter::repeat_n(0u8, rep));
                            }
                            _ => return Err("invalid code length symbol".into()),
                        }
                    }
                    if lens.len() != hlit + hdist {
                        return Err("code length table overflow".into());
                    }
                    (Huffman::build(&lens[..hlit])?, Huffman::build(&lens[hlit..])?)
                };

                loop {
                    let sym = lit_tree.decode(&mut bits)?;
                    if sym < 256 {
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let li = (sym - 257) as usize;
                        if li >= LEN_BASE.len() {
                            return Err("invalid deflate length symbol".into());
                        }
                        let length = LEN_BASE[li] as usize + bits.take(LEN_EXTRA[li] as u32)? as usize;
                        let di = dist_tree.decode(&mut bits)? as usize;
                        if di >= DIST_BASE.len() {
                            return Err("invalid deflate distance symbol".into());
                        }
                        let dist = DIST_BASE[di] as usize + bits.take(DIST_EXTRA[di] as u32)? as usize;
                        if dist == 0 || dist > out.len() {
                            return Err("deflate distance before start of output".into());
                        }
                        if out.len() as u64 + length as u64 > MAX_EXTRACT_BYTES {
                            return Err("deflate output exceeds safety cap".into());
                        }
                        for _ in 0..length {
                            let b = out[out.len() - dist];
                            out.push(b);
                        }
                    }
                }
            }
            _ => return Err("reserved deflate block type".into()),
        }
        if bfinal != 0 {
            break;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anti_zip_slip_blocks_traversal_absolute_drive_and_ads_paths() {
        let root = Path::new(r"C:\Temp\Extract");
        assert_eq!(safe_extract_path(root, "docs/readme.txt").unwrap(), root.join("docs").join("readme.txt"));
        assert!(safe_extract_path(root, "../evil.exe").is_err());
        assert!(safe_extract_path(root, r"..\evil.exe").is_err());
        assert!(safe_extract_path(root, "a/b/../../../escape.txt").is_err());
        assert!(safe_extract_path(root, r"C:\Windows\System32\evil.dll").is_err());
        assert!(safe_extract_path(root, "/etc/passwd").is_err());
        assert!(safe_extract_path(root, r"\\server\share\x.txt").is_err());
        assert!(safe_extract_path(root, "file.txt:Zone.Identifier").is_err());
        assert!(safe_extract_path(root, "bad\0name.txt").is_err());
    }

    #[test]
    fn compress_and_extract_round_trip_with_progress_and_crc() {
        let base = std::env::temp_dir().join(format!("balam_zip_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let src = base.join("folder");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("hello.txt"), b"Hola Balam Files!").unwrap();
        fs::write(src.join("sub").join("data.bin"), vec![0xABu8; 4096]).unwrap();

        let archive = base.join("test.zip");
        let mut updates = 0usize;
        compress_paths(std::slice::from_ref(&src), &archive, |_, _| updates += 1).unwrap();
        assert!(archive.is_file());
        assert!(updates >= 2);

        let out = base.join("out");
        let count = extract_zip(&archive, &out, |_, _| {}).unwrap();
        assert!(count >= 4);
        assert_eq!(fs::read(out.join("folder").join("hello.txt")).unwrap(), b"Hola Balam Files!");
        assert_eq!(fs::read(out.join("folder").join("sub").join("data.bin")).unwrap(), vec![0xABu8; 4096]);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn inflate_raw_decompresses_fixed_huffman_stream() {
        // RFC 1951 fixed Huffman raw deflate of "hello hello hello"
        let deflated: &[u8] = &[0xCB, 0x48, 0xCD, 0xC9, 0xC9, 0x57, 0xC8, 0x40, 0x90, 0x00];
        let out = inflate_raw(deflated, 32).unwrap();
        assert_eq!(out, b"hello hello hello");
    }
}
