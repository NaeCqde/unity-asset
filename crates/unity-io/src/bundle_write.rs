//! Writing a UnityFS bundle: node stream, storage blocks, block table, header.
//!
//! Layout rules, as observed in Unity 2022.3 bundles and followed here: the header is
//! padded to 16 bytes (version 7+), the compressed block table follows, the data blocks
//! start on a 16-byte boundary when the `0x200` flag is set, and blocks are stored back to
//! back with no padding between them. Directory nodes tile the decompressed stream with no
//! gaps, in directory order.

use crate::bundle::{node_range, BlockInfo, Bundle, BundleNode};
use crate::compression::{compress, compress_chunks, Compression};
use crate::writer::Writer;
use anyhow::{anyhow, bail, Context, Result};
use std::borrow::Cow;
use std::path::Path;

/// Header flag: the block table sits at the end of the file (never written).
const FLAG_INFO_AT_END: u32 = 0x80;
/// Header flag: align the first data block to 16 bytes.
const FLAG_INFO_PADDED: u32 = 0x200;
/// Unity's LZ4 chunk size.
pub const DEFAULT_BLOCK_SIZE: usize = 128 * 1024;

/// How a bundle is written.
#[derive(Clone, Debug)]
pub struct WriteOptions {
    /// Compression of the storage blocks (and, unless `None`, of the block table: LZ4).
    pub compression: Compression,
    /// Uncompressed bytes per storage block; `0` stores the whole stream as one block.
    pub block_size: usize,
    /// Keep the directory order of the source; otherwise SerializedFiles come first.
    pub preserve_node_order: bool,
    /// Write unchanged blocks (and an unchanged block table) back exactly as they were read,
    /// when their boundaries and compression type match. This keeps untouched data
    /// byte-identical to the original compressor's output and skips recompressing it.
    pub reuse_blocks: bool,
    /// Compression type to *label* the block table + directory with, overriding the one the
    /// writer would use. LZ4 (2) and LZ4HC (3) are decoded by the same routine and only
    /// differ on the compressing side, so a caller that wants the editor's header flags
    /// (`0x43`, `0x243`) can label LZ4 data as LZ4HC. `None` keeps the writer's choice.
    pub info_flag_bits: Option<u32>,
    /// Compress the block table with this format instead of following `compression`. Unity
    /// always LZ4-compresses the table, even when the storage blocks are uncompressed (its
    /// header flags keep the low bits `0x3`), so a caller reproducing the editor's header
    /// sets this to [`Compression::Lz4`].
    pub info_compression: Option<Compression>,
}

impl Default for WriteOptions {
    fn default() -> Self {
        WriteOptions {
            compression: Compression::Lz4,
            block_size: DEFAULT_BLOCK_SIZE,
            preserve_node_order: true,
            reuse_blocks: true,
            info_flag_bits: None,
            info_compression: None,
        }
    }
}

impl WriteOptions {
    /// The settings the source bundle was written with: its block compression and block
    /// size. Writing an unchanged bundle with these reproduces the original file exactly.
    pub fn like(bundle: &Bundle) -> WriteOptions {
        let compression = bundle
            .blocks
            .first()
            .and_then(|b| Compression::from_flags(u32::from(b.flags)).ok())
            .unwrap_or(Compression::Lz4);
        let block_size = if bundle.blocks.len() <= 1 {
            0
        } else {
            bundle
                .blocks
                .iter()
                .map(|b| b.uncompressed_size as usize)
                .max()
                .unwrap_or(0)
        };
        WriteOptions {
            compression,
            block_size,
            ..WriteOptions::default()
        }
    }
}

/// A storage block ready to be written.
struct Packed<'a> {
    info: BlockInfo,
    bytes: Cow<'a, [u8]>,
}

impl Bundle {
    /// Serialize the bundle: SerializedFiles are re-serialized (so edits are included),
    /// resources are copied byte-for-byte, then everything is repacked per `options`.
    pub fn to_bytes(&self, options: &WriteOptions) -> Result<Vec<u8>> {
        let (nodes, stream) = self.build_stream(options)?;
        let blocks = self.pack_blocks(&stream, options)?;
        let infos: Vec<BlockInfo> = blocks.iter().map(|b| b.info).collect();
        let info_raw = encode_info(&infos, &nodes)?;
        let (info_bytes, info_mode_bits) = self.pack_info(&info_raw, options)?;
        let flags = (self.header.flags & !0x3F & !FLAG_INFO_AT_END) | info_mode_bits;
        let data_len: usize = blocks.iter().map(|b| b.bytes.len()).sum();
        let mut w = Writer::with_capacity(data_len + info_bytes.len() + 256);
        w.bytes(b"UnityFS\0");
        w.be_u32(self.header.version);
        w.cstr(&self.header.unity_version);
        w.cstr(&self.header.unity_revision);
        let size_at = w.len();
        w.be_i64(0);
        w.be_u32(u32::try_from(info_bytes.len()).context("block table size")?);
        w.be_u32(u32::try_from(info_raw.len()).context("block table size")?);
        w.be_u32(flags);
        if self.header.version >= 7 {
            w.align(16);
        }
        w.bytes(&info_bytes);
        if flags & FLAG_INFO_PADDED != 0 {
            w.align(16);
        }
        for b in &blocks {
            w.bytes(&b.bytes);
        }
        let total = (w.len() as i64).to_be_bytes();
        w.as_mut_slice()[size_at..size_at + 8].copy_from_slice(&total);
        Ok(w.into_vec())
    }

    /// Serialize and write the bundle to `path`.
    pub fn write(&self, path: impl AsRef<Path>, options: &WriteOptions) -> Result<()> {
        let path = path.as_ref();
        let bytes = self.to_bytes(options)?;
        std::fs::write(path, bytes).with_context(|| format!("writing {}", path.display()))
    }

    /// The new directory and the concatenated, decompressed node stream.
    fn build_stream(&self, options: &WriteOptions) -> Result<(Vec<BundleNode>, Vec<u8>)> {
        let mut order: Vec<usize> = (0..self.nodes.len()).collect();
        if !options.preserve_node_order {
            order.sort_by_key(|&i| !self.nodes[i].is_serialized());
        }
        let file_of: Vec<Option<usize>> = {
            let mut k = 0;
            self.nodes
                .iter()
                .map(|n| {
                    n.is_serialized().then(|| {
                        k += 1;
                        k - 1
                    })
                })
                .collect()
        };
        let mut stream = Vec::with_capacity(self.data.len());
        let mut nodes = Vec::with_capacity(order.len());
        for i in order {
            let node = &self.nodes[i];
            let offset = stream.len() as u64;
            match file_of[i] {
                Some(k) => {
                    let file = self
                        .files
                        .get(k)
                        .ok_or_else(|| anyhow!("no SerializedFile for node {}", node.path))?;
                    stream.extend_from_slice(&file.to_bytes()?);
                }
                None => {
                    let range = node_range(node, self.data.len())?;
                    stream.extend_from_slice(&self.data[range]);
                }
            }
            nodes.push(BundleNode {
                path: node.path.clone(),
                flags: node.flags,
                offset,
                size: stream.len() as u64 - offset,
            });
        }
        Ok((nodes, stream))
    }

    fn pack_blocks<'a>(&'a self, stream: &[u8], options: &WriteOptions) -> Result<Vec<Packed<'a>>> {
        let size = if options.block_size == 0 {
            stream.len().max(1)
        } else {
            options.block_size
        };
        let streamed = self.blocks.first().map_or(0, |b| b.flags & !0x3F);
        let mut original_start = Vec::with_capacity(self.blocks.len());
        let mut at = 0usize;
        for b in &self.blocks {
            original_start.push(at);
            at += b.uncompressed_size as usize;
        }
        let mut slots: Vec<Option<Packed<'a>>> = Vec::new();
        let mut todo: Vec<(usize, &[u8])> = Vec::new();
        for (n, chunk) in stream.chunks(size).enumerate() {
            let start = n * size;
            let reused = options
                .reuse_blocks
                .then(|| original_start.binary_search(&start).ok())
                .flatten()
                .filter(|&j| {
                    let b = &self.blocks[j];
                    b.uncompressed_size as usize == chunk.len()
                        && Compression::from_flags(u32::from(b.flags)).ok()
                            == Some(options.compression)
                        && self.data.get(start..start + chunk.len()) == Some(chunk)
                });
            match reused {
                Some(j) => slots.push(Some(Packed {
                    info: self.blocks[j],
                    bytes: Cow::Borrowed(&self.source.raw[self.source.blocks[j].clone()]),
                })),
                None => {
                    slots.push(None);
                    todo.push((n, chunk));
                }
            }
        }
        let chunks: Vec<&[u8]> = todo.iter().map(|(_, c)| *c).collect();
        let packed = compress_chunks(&chunks, options.compression)?;
        for ((n, chunk), bytes) in todo.into_iter().zip(packed) {
            let (mode, bytes) =
                if options.compression == Compression::Lz4 && bytes.len() >= chunk.len() {
                    (Compression::None, chunk.to_vec())
                } else {
                    (options.compression, bytes)
                };
            slots[n] = Some(Packed {
                info: BlockInfo {
                    uncompressed_size: u32::try_from(chunk.len()).context("block size")?,
                    compressed_size: u32::try_from(bytes.len()).context("block size")?,
                    flags: streamed | mode.flag_bits() as u16,
                },
                bytes: Cow::Owned(bytes),
            });
        }
        slots
            .into_iter()
            .map(|s| s.ok_or_else(|| anyhow!("a block was not packed")))
            .collect()
    }

    /// Compress the block table; returns the bytes and the header's compression bits.
    fn pack_info<'a>(
        &'a self,
        info_raw: &[u8],
        options: &WriteOptions,
    ) -> Result<(Cow<'a, [u8]>, u32)> {
        let wanted = match options.info_compression {
            Some(compression) => compression,
            None if options.compression == Compression::None => Compression::None,
            None => Compression::Lz4,
        };
        let old_bits = self.header.flags & 0x3F;
        if options.reuse_blocks
            && self.source.info_raw == info_raw
            && Compression::from_flags(old_bits).ok() == Some(wanted)
        {
            return Ok((
                Cow::Borrowed(&self.source.raw[self.source.info.clone()]),
                old_bits,
            ));
        }
        let packed = compress(info_raw, wanted)?;
        if wanted != Compression::None && packed.len() >= info_raw.len() {
            return Ok((Cow::Owned(info_raw.to_vec()), 0));
        }
        let bits = match options.info_flag_bits {
            Some(bits) if wanted == Compression::Lz4 => bits & 0x3F,
            _ => wanted.flag_bits(),
        };
        Ok((Cow::Owned(packed), bits))
    }
}

/// The block table + directory: stream hash (zeros, as Unity 2022 writes it), blocks, nodes.
fn encode_info(blocks: &[BlockInfo], nodes: &[BundleNode]) -> Result<Vec<u8>> {
    let mut w = Writer::new();
    w.zeros(16);
    w.be_i32(i32::try_from(blocks.len()).context("block count")?);
    for b in blocks {
        w.be_u32(b.uncompressed_size);
        w.be_u32(b.compressed_size);
        w.be_u16(b.flags);
    }
    w.be_i32(i32::try_from(nodes.len()).context("node count")?);
    for n in nodes {
        if n.path.contains('\0') {
            bail!("node path {:?} contains a NUL", n.path);
        }
        w.be_i64(i64::try_from(n.offset).context("node offset")?);
        w.be_i64(i64::try_from(n.size).context("node size")?);
        w.be_u32(n.flags);
        w.cstr(&n.path);
    }
    Ok(w.into_vec())
}
