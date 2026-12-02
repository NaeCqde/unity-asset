//! UnityFS block compression: none, LZMA, LZ4 and LZ4HC, decoded in parallel.

use anyhow::{anyhow, bail, Result};
use std::sync::Mutex;

/// Compression type stored in the low six bits of the bundle and block flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compression {
    /// Stored as is.
    None,
    /// Unity's LZMA variant: five property bytes then the raw stream.
    Lzma,
    /// LZ4 block format (also used by LZ4HC, which only differs when compressing).
    Lz4,
}

impl Compression {
    /// Decode the `flags & 0x3F` compression field.
    pub fn from_flags(flags: u32) -> Result<Compression> {
        match flags & 0x3F {
            0 => Ok(Compression::None),
            1 => Ok(Compression::Lzma),
            2 | 3 => Ok(Compression::Lz4),
            m => bail!("unknown compression type {m}"),
        }
    }
}

/// Decompress `src` into exactly `dst.len()` bytes.
pub fn decompress_into(src: &[u8], dst: &mut [u8], mode: Compression) -> Result<()> {
    match mode {
        Compression::None => {
            if src.len() != dst.len() {
                bail!(
                    "stored block is {} bytes, expected {}",
                    src.len(),
                    dst.len()
                );
            }
            dst.copy_from_slice(src);
        }
        Compression::Lz4 => {
            let n = lz4_flex::block::decompress_into(src, dst).map_err(|e| anyhow!("lz4: {e}"))?;
            if n != dst.len() {
                bail!("lz4 block produced {n} bytes, expected {}", dst.len());
            }
        }
        Compression::Lzma => {
            if src.len() < 5 {
                bail!("short LZMA block");
            }
            // Unity omits the 8-byte uncompressed size of the .lzma header; splice it in.
            let mut input = Vec::with_capacity(src.len() + 8);
            input.extend_from_slice(&src[..5]);
            input.extend_from_slice(&(dst.len() as u64).to_le_bytes());
            input.extend_from_slice(&src[5..]);
            let mut out = Vec::with_capacity(dst.len());
            lzma_rs::lzma_decompress(&mut std::io::Cursor::new(input), &mut out)
                .map_err(|e| anyhow!("lzma: {e:?}"))?;
            if out.len() != dst.len() {
                bail!(
                    "lzma block produced {} bytes, expected {}",
                    out.len(),
                    dst.len()
                );
            }
            dst.copy_from_slice(&out);
        }
    }
    Ok(())
}

/// Decompress `src` into a new vector of `size` bytes.
pub fn decompress(src: &[u8], size: usize, mode: Compression) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    out.try_reserve_exact(size)
        .map_err(|_| anyhow!("cannot allocate {size} bytes for a decompressed block"))?;
    out.resize(size, 0);
    decompress_into(src, &mut out, mode)?;
    Ok(out)
}

/// One block of a bundle: its compressed bytes, its decoded size and its compression.
pub struct BlockJob<'a> {
    /// Compressed bytes.
    pub src: &'a [u8],
    /// Decoded size in bytes.
    pub size: usize,
    /// How `src` is compressed.
    pub mode: Compression,
}

/// Decode all blocks into one contiguous buffer using up to `available_parallelism` threads.
pub fn decompress_blocks(jobs: &[BlockJob<'_>]) -> Result<Vec<u8>> {
    let total = jobs
        .iter()
        .try_fold(0usize, |a, j| a.checked_add(j.size))
        .ok_or_else(|| anyhow!("block sizes overflow"))?;
    let mut out = Vec::new();
    out.try_reserve_exact(total)
        .map_err(|_| anyhow!("cannot allocate {total} bytes for the decompressed stream"))?;
    out.resize(total, 0);
    let mut work: Vec<(&BlockJob<'_>, &mut [u8])> = Vec::with_capacity(jobs.len());
    let mut rest: &mut [u8] = &mut out;
    for job in jobs {
        let (head, tail) = rest.split_at_mut(job.size);
        work.push((job, head));
        rest = tail;
    }
    work.reverse();
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(work.len().max(1));
    let queue = Mutex::new(work);
    let failure: Mutex<Option<anyhow::Error>> = Mutex::new(None);
    let run = || loop {
        let item = queue.lock().unwrap_or_else(|e| e.into_inner()).pop();
        let Some((job, dst)) = item else { break };
        if let Err(e) = decompress_into(job.src, dst, job.mode) {
            let mut slot = failure.lock().unwrap_or_else(|e| e.into_inner());
            slot.get_or_insert(e);
            break;
        }
    };
    if threads <= 1 {
        run();
    } else {
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(run);
            }
        });
    }
    match failure.into_inner().unwrap_or_else(|e| e.into_inner()) {
        Some(e) => Err(e),
        None => Ok(out),
    }
}

/// Compress `src` into one storage block of the given type.
///
/// LZ4 uses `lz4_flex`'s block encoder (the decoder-compatible fast mode, not LZ4HC).
/// LZMA uses `lzma-rs`, whose encoder only emits literals: the stream is valid for Unity's
/// decoder but about the size of the input (a few bytes larger). Output of the LZMA
/// mode is the five property bytes followed by the raw stream, without the `.lzma` size.
pub fn compress(src: &[u8], mode: Compression) -> Result<Vec<u8>> {
    match mode {
        Compression::None => Ok(src.to_vec()),
        Compression::Lz4 => Ok(lz4_flex::block::compress(src)),
        Compression::Lzma => {
            let options = lzma_rs::compress::Options {
                unpacked_size: lzma_rs::compress::UnpackedSize::SkipWritingToHeader,
            };
            let mut out = Vec::new();
            lzma_rs::lzma_compress_with_options(&mut std::io::Cursor::new(src), &mut out, &options)
                .map_err(|e| anyhow!("lzma: {e}"))?;
            Ok(out)
        }
    }
}

/// Compress every chunk with `mode`, one result per input, using all cores.
pub fn compress_chunks(chunks: &[&[u8]], mode: Compression) -> Result<Vec<Vec<u8>>> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: Mutex<Vec<Option<Result<Vec<u8>>>>> =
        Mutex::new((0..chunks.len()).map(|_| None).collect());
    let run = || loop {
        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let Some(chunk) = chunks.get(i) else { break };
        let packed = compress(chunk, mode);
        let mut slots = results.lock().unwrap_or_else(|e| e.into_inner());
        slots[i] = Some(packed);
    };
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(chunks.len().max(1));
    if threads <= 1 {
        run();
    } else {
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(run);
            }
        });
    }
    let slots = results.into_inner().unwrap_or_else(|e| e.into_inner());
    slots
        .into_iter()
        .map(|slot| slot.unwrap_or_else(|| Err(anyhow!("a compression worker did not finish"))))
        .collect()
}

impl Compression {
    /// The value stored in the low six bits of flags.
    pub fn flag_bits(self) -> u32 {
        match self {
            Compression::None => 0,
            Compression::Lzma => 1,
            Compression::Lz4 => 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{decompress, decompress_blocks, BlockJob, Compression};

    #[test]
    fn stored_blocks_round_trip() {
        let a = [1u8, 2, 3];
        let b = [4u8, 5];
        let jobs = [
            BlockJob {
                src: &a,
                size: 3,
                mode: Compression::None,
            },
            BlockJob {
                src: &b,
                size: 2,
                mode: Compression::None,
            },
        ];
        assert_eq!(decompress_blocks(&jobs).unwrap(), [1, 2, 3, 4, 5]);
    }

    #[test]
    fn lz4_block_round_trip() {
        let raw = b"hello hello hello hello hello".to_vec();
        let packed = lz4_flex::block::compress(&raw);
        assert_eq!(
            decompress(&packed, raw.len(), Compression::Lz4).unwrap(),
            raw
        );
        assert!(decompress(&packed, raw.len() + 1, Compression::Lz4).is_err());
    }

    #[test]
    fn every_mode_round_trips() {
        let raw: Vec<u8> = (0..5000u32).flat_map(|i| (i % 97).to_le_bytes()).collect();
        for mode in [Compression::None, Compression::Lz4, Compression::Lzma] {
            let packed = super::compress(&raw, mode).unwrap();
            assert_eq!(
                decompress(&packed, raw.len(), mode).unwrap(),
                raw,
                "{mode:?}"
            );
        }
    }

    #[test]
    fn chunks_keep_their_order() {
        let a = vec![1u8; 1000];
        let b = vec![2u8; 10];
        let out = super::compress_chunks(&[&a, &b], Compression::Lz4).unwrap();
        assert_eq!(decompress(&out[0], 1000, Compression::Lz4).unwrap(), a);
        assert_eq!(decompress(&out[1], 10, Compression::Lz4).unwrap(), b);
    }

    #[test]
    fn unknown_mode_is_an_error() {
        assert!(Compression::from_flags(9).is_err());
    }
}
