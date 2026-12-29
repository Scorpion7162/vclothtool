mod read;
pub(crate) use read::read_clothing;

use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};

// On-disk layout reference:
// https://github.com/dexyfex/CodeWalker/blob/master/CodeWalker.Core/GameFiles/RpfFile.cs
const VERSION: u32 = 0x5250_4637;
const OPEN: u32 = 0x4e45_504f;
const DIRECTORY: u32 = 0x7fff_ff00;
const SECTOR: u64 = 512;
const RESOURCE_OFFSET_BIT: u32 = 0x80_0000;
const LARGE_RESOURCE: u32 = 0xff_ffff;

#[derive(Clone, Copy)]
pub enum Source<'a> {
    Bytes(&'a [u8]),
    File(&'a Path),
}

enum Data<'a> {
    Directory(BTreeMap<String, usize>),
    File(Source<'a>),
}

struct Node<'a> {
    name: String,
    data: Data<'a>,
}

fn archive_tree<'a>(files: &[(&str, Source<'a>)]) -> Result<Vec<Node<'a>>> {
    let directory = || Data::Directory(BTreeMap::new());
    let mut tree = vec![Node {
        name: String::new(),
        data: directory(),
    }];
    for &(path, source) in files {
        let mut parent = 0;
        let mut parts = path.split('/').peekable();
        while let Some(part) = parts.next() {
            ensure!(
                !part.is_empty()
                    && part != "."
                    && part != ".."
                    && part.len() <= 256
                    && part.bytes().all(|byte| byte == b' '
                        || (byte.is_ascii_graphic() && !matches!(byte, b'\\' | b':'))),
                "Invalid RPF entry path {path:?}"
            );
            let name = part.to_ascii_lowercase();
            let next_free = tree.len();
            let Data::Directory(children) = &mut tree[parent].data else {
                anyhow::bail!("File collides with a directory in RPF path {path}");
            };
            let last = parts.peek().is_none();
            let next = if let Some(&existing) = children.get(&name) {
                ensure!(!last, "Duplicate RPF path {path}");
                existing
            } else {
                children.insert(name.clone(), next_free);
                let data = if last {
                    Data::File(source)
                } else {
                    directory()
                };
                tree.push(Node { name, data });
                next_free
            };
            parent = next;
        }
    }
    Ok(tree)
}

fn put(row: &mut [u8; 16], offset: usize, value: u32) {
    row[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn words(bytes: &[u8]) -> Result<(u32, u32)> {
    let flags = bytes.get(8..16).context("Truncated RSC7 resource header")?;
    Ok((
        u32::from_le_bytes(flags[..4].try_into()?),
        u32::from_le_bytes(flags[4..].try_into()?),
    ))
}

fn pad(writer: &mut impl Write, count: u64) -> Result<()> {
    let zeroes = [0; SECTOR as usize];
    for _ in 0..count / SECTOR {
        writer.write_all(&zeroes)?;
    }
    writer.write_all(&zeroes[..(count % SECTOR) as usize])?;
    Ok(())
}

fn write_resource(writer: &mut impl Write, bytes: &[u8]) -> Result<()> {
    if bytes.starts_with(b"RSC7") && bytes.len() >= LARGE_RESOURCE as usize {
        // The TOC sentinel tells readers to obtain the actual length from
        // four noncontiguous header bytes. The flags remain intact in the TOC.
        let mut header: [u8; 16] = bytes[..16].try_into()?;
        let size = u32::try_from(bytes.len())?.to_le_bytes();
        for (offset, value) in [7, 14, 5, 2].into_iter().zip(size) {
            header[offset] = value;
        }
        writer.write_all(&header)?;
        writer.write_all(&bytes[16..])?;
    } else {
        writer.write_all(bytes)?;
    }
    Ok(())
}

fn source_preflight(source: Source<'_>, name: &str) -> Result<(u32, Option<(u32, u32)>)> {
    match source {
        Source::Bytes(bytes) => {
            let length = u32::try_from(bytes.len())
                .with_context(|| format!("RPF entry {name} exceeds 4 GiB"))?;
            let rsc = if bytes.starts_with(b"RSC7") {
                Some(words(bytes).with_context(|| format!("Reading resource entry {name}"))?)
            } else {
                None
            };
            Ok((length, rsc))
        }
        Source::File(path) => {
            let mut file = fs::File::open(path)
                .with_context(|| format!("Opening RPF entry {}", path.display()))?;
            let len = file.metadata()?.len();
            let length =
                u32::try_from(len).with_context(|| format!("RPF entry {name} exceeds 4 GiB"))?;
            let mut header = [0u8; 16];
            let read_len = file.read(&mut header)?;
            let rsc = if read_len >= 4 && &header[..4] == b"RSC7" {
                ensure!(read_len == 16, "Truncated RSC7 resource header");
                Some(words(&header).with_context(|| format!("Reading resource entry {name}"))?)
            } else {
                None
            };
            Ok((length, rsc))
        }
    }
}

fn write_source(writer: &mut impl Write, source: Source<'_>, expected_len: u32) -> Result<()> {
    match source {
        Source::Bytes(bytes) => write_resource(writer, bytes),
        Source::File(path) => {
            let mut file = fs::File::open(path)
                .with_context(|| format!("Reading RPF entry {}", path.display()))?;
            let mut header = [0u8; 16];
            let mut written = 0u64;
            // Only sentinel-sized resources need a rewritten header. Stream
            // ordinary entries in one pass without a separate 16-byte read.
            if expected_len >= LARGE_RESOURCE {
                file.read_exact(&mut header)?;
                if &header[..4] == b"RSC7" {
                    let size = expected_len.to_le_bytes();
                    for (offset, value) in [7, 14, 5, 2].into_iter().zip(size) {
                        header[offset] = value;
                    }
                }
                writer.write_all(&header)?;
                written = 16;
            }
            written += crate::progress::copy(file, writer)?;
            ensure!(
                written == u64::from(expected_len),
                "RPF entry {} changed size during write",
                path.display()
            );
            Ok(())
        }
    }
}

/// Write an OPEN RPF7 archive to an empty destination. Entry paths use '/' and
/// are lowercased. RSC7 payloads become resource entries and all other payloads,
/// including nested RPFs, become uncompressed binary entries.
#[cfg(test)]
pub fn write<W: Write + Seek>(writer: &mut W, files: &[(&str, &[u8])]) -> Result<()> {
    let sources: Vec<(&str, Source<'_>)> = files
        .iter()
        .map(|&(name, bytes)| (name, Source::Bytes(bytes)))
        .collect();
    write_sources(writer, &sources)
}

pub fn write_sources<W: Write + Seek>(writer: &mut W, files: &[(&str, Source<'_>)]) -> Result<()> {
    ensure!(
        writer.stream_position()? == 0 && writer.seek(SeekFrom::End(0))? == 0,
        "RPF writer requires an empty destination"
    );
    let tree = archive_tree(files)?;
    let mut order = vec![0];
    let mut rows = Vec::with_capacity(tree.len());
    let mut names = Vec::new();
    let mut offsets = BTreeMap::new();
    let mut cursor = 0;

    while let Some(&id) = order.get(cursor) {
        let node = &tree[id];
        let name = node.name.as_str();
        let name_offset = if let Some(&offset) = offsets.get(name) {
            offset
        } else {
            let offset = u16::try_from(names.len())
                .context("RPF entry names exceed the 16-bit name table")?;
            offsets.insert(name, offset);
            names.extend_from_slice(name.as_bytes());
            names.push(0);
            offset
        };
        let mut row = [0; 16];
        put(&mut row, 0, u32::from(name_offset));
        if let Data::Directory(children) = &node.data {
            put(&mut row, 4, DIRECTORY);
            put(&mut row, 8, u32::try_from(order.len())?);
            put(&mut row, 12, u32::try_from(children.len())?);
            order.extend(children.values().copied());
        }
        rows.push(row);
        cursor += 1;
    }
    names.resize(names.len().next_multiple_of(16), 0);
    let header_used = 16 + u64::try_from(rows.len())? * 16 + u64::try_from(names.len())?;
    let header_padded = header_used.next_multiple_of(SECTOR);
    let mut next_sector = header_padded / SECTOR;

    let mut lengths = vec![0u32; tree.len()];
    for (row, &id) in rows.iter_mut().zip(&order) {
        let Data::File(source) = tree[id].data else {
            continue;
        };
        let name = &tree[id].name;
        let (length, rsc) = source_preflight(source, name)?;
        lengths[id] = length;
        ensure!(
            next_sector < u64::from(RESOURCE_OFFSET_BIT),
            "RPF entry {name} exceeds the 23-bit sector offset"
        );
        let sector = u32::try_from(next_sector)?;
        let (size, offset) = if let Some((system, graphics)) = rsc {
            put(row, 8, system);
            put(row, 12, graphics);
            (length.min(LARGE_RESOURCE), sector | RESOURCE_OFFSET_BIT)
        } else {
            put(row, 8, length);
            (0, sector)
        };
        row[2..5].copy_from_slice(&size.to_le_bytes()[..3]);
        row[5..8].copy_from_slice(&offset.to_le_bytes()[..3]);
        next_sector += u64::from(length).div_ceil(SECTOR).max(1);
    }
    ensure!(
        next_sector <= u64::from(RESOURCE_OFFSET_BIT),
        "RPF archive exceeds 4 GiB"
    );

    for word in [
        VERSION,
        u32::try_from(rows.len())?,
        u32::try_from(names.len())?,
        OPEN,
    ] {
        writer.write_all(&word.to_le_bytes())?;
    }
    writer.write_all(rows.as_flattened())?;
    drop(rows);
    writer.write_all(&names)?;
    pad(writer, header_padded - header_used)?;
    for id in order {
        if let Data::File(source) = tree[id].data {
            let length = lengths[id];
            write_source(writer, source, length)?;
            let length = u64::from(length);
            pad(writer, length.next_multiple_of(SECTOR).max(SECTOR) - length)?;
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{Source, write, write_sources};
    use anyhow::Result;
    use std::{
        collections::{BTreeMap, BTreeSet},
        fs,
        io::Cursor,
    };

    type Decoded<'a> = (&'a [u8], Option<(u32, u32)>);

    // Decode by following directory child spans and sector offsets from the
    // on-disk TOC. Expected format values are independent of the encoder.
    pub(crate) fn decode(bytes: &[u8]) -> BTreeMap<String, Decoded<'_>> {
        let word = |b: &[u8]| u32::from_le_bytes(b[..4].try_into().unwrap());
        let triplet = |b: &[u8]| word(&[b[0], b[1], b[2], 0]);
        assert_eq!(&bytes[..4], b"7FPR");
        assert_eq!(&bytes[12..16], b"OPEN");
        let count = word(&bytes[4..]) as usize;
        let entries = bytes[16..16 + count * 16].as_chunks::<16>().0;
        let names_length = word(&bytes[8..]) as usize;
        assert_eq!(names_length % 16, 0);
        let names = &bytes[16 + count * 16..][..names_length];
        let mut files = BTreeMap::new();
        let mut queue = vec![(0, String::new())];
        let mut seen = BTreeSet::new();
        let mut sectors = BTreeSet::new();
        while let Some((index, parent)) = queue.pop() {
            assert!(seen.insert(index));
            let entry = &entries[index];
            let directory = word(&entry[4..]) == 0x7fff_ff00;
            let name_offset = if directory {
                word(entry)
            } else {
                word(entry) & 0xffff
            };
            let name = names[name_offset as usize..]
                .split(|&byte| byte == 0)
                .next()
                .unwrap();
            let name = std::str::from_utf8(name).unwrap();
            let path = format!("{parent}{name}");
            if directory {
                let start = word(&entry[8..]) as usize;
                let count = word(&entry[12..]) as usize;
                let prefix = if path.is_empty() {
                    path
                } else {
                    format!("{path}/")
                };
                for child in start..start + count {
                    queue.push((child, prefix.clone()));
                }
                continue;
            }
            let offset = triplet(&entry[5..]);
            let start = (offset & 0x7f_ffff) as usize * 512;
            assert!(start >= (16 + entries.len() * 16 + names_length).next_multiple_of(512));
            let (size, flags) = if offset & 0x80_0000 != 0 {
                let mut length = triplet(&entry[2..]);
                if length == 0xff_ffff {
                    length = word(&[
                        bytes[start + 7],
                        bytes[start + 14],
                        bytes[start + 5],
                        bytes[start + 2],
                    ]);
                }
                (length, Some((word(&entry[8..]), word(&entry[12..]))))
            } else {
                assert_eq!(triplet(&entry[2..]), 0);
                assert_eq!(word(&entry[12..]), 0);
                (word(&entry[8..]), None)
            };
            let end = start + size as usize;
            for sector in start / 512..end.div_ceil(512).max(start / 512 + 1) {
                assert!(sectors.insert(sector));
            }
            assert!(files.insert(path, (&bytes[start..end], flags)).is_none());
        }
        assert_eq!(seen.len(), entries.len());
        files
    }

    fn encode(files: &[(&str, &[u8])]) -> Result<Vec<u8>> {
        let mut output = Cursor::new(Vec::new());
        write(&mut output, files)?;
        Ok(output.into_inner())
    }

    #[test]
    fn sorted_directory_tree_with_nested_archive_and_resource() -> Result<()> {
        let resource = b"RSC7\x02\x00\x00\x00\x04\x03\x02\x01\x08\x07\x06\x05data";
        let inner = encode(&[("freemode/jeans.ydd", resource)])?;
        let files: [(&str, &[u8]); 4] = [
            ("x64/models/stream.rpf", &inner),
            ("setup2.xml", b"<root/>"),
            ("x64/data/meta.xml", b"<meta/>"),
            ("empty", b""),
        ];
        let outer = encode(&files)?;
        let mut reversed = files;
        reversed.reverse();
        assert_eq!(outer, encode(&reversed)?);
        assert_eq!(outer.len() % 512, 0);
        let decoded = decode(&outer);
        assert_eq!(decoded["setup2.xml"], (b"<root/>".as_slice(), None));
        assert_eq!(decoded["x64/data/meta.xml"], (b"<meta/>".as_slice(), None));
        assert_eq!(decoded["empty"], (b"".as_slice(), None));
        let (nested, flags) = decoded["x64/models/stream.rpf"];
        assert_eq!(flags, None);
        assert_eq!(
            decode(nested)["freemode/jeans.ydd"],
            (resource.as_slice(), Some((0x0102_0304, 0x0506_0708)))
        );
        Ok(())
    }

    #[test]
    fn ordinary_file_sources_match_in_memory_archives() -> Result<()> {
        let resource = b"RSC7\x02\x00\x00\x00\x04\x03\x02\x01\x08\x07\x06\x05data";
        let file = tempfile::NamedTempFile::new()?;
        fs::write(file.path(), resource)?;
        let mut output = Cursor::new(Vec::new());
        write_sources(&mut output, &[("top.ydd", Source::File(file.path()))])?;
        assert_eq!(output.into_inner(), encode(&[("top.ydd", resource)])?);
        Ok(())
    }

    #[test]
    fn large_resource_length_uses_header_sentinel() -> Result<()> {
        let mut resource = vec![0xa5; 0x100_0001];
        resource[..16].copy_from_slice(b"RSC7\x02\x00\x00\x00\x04\x03\x02\x01\x08\x07\x06\x05");
        let archive = encode(&[("large.ytd", &resource)])?;
        let decoded = decode(&archive);
        let (data, flags) = decoded["large.ytd"];
        assert_eq!(flags, Some((0x0102_0304, 0x0506_0708)));
        assert_eq!(data.len(), resource.len());
        assert_eq!(&data[16..], &resource[16..]);
        assert_eq!([data[7], data[14], data[5], data[2]], [1, 0, 0, 1]);
        Ok(())
    }

    #[test]
    fn rejects_invalid_paths_and_resources_before_writing() -> Result<()> {
        for paths in [
            vec![("../escaped", b"file".as_slice())],
            vec![("mesh.YDD", b"file"), ("MESH.ydd", b"file")],
            vec![("data", b"file"), ("data/item", b"file")],
            vec![("data/item", b"file"), ("data", b"file")],
            vec![("short.ymt", b"RSC7")],
        ] {
            let mut output = Cursor::new(Vec::new());
            assert!(write(&mut output, &paths).is_err());
            assert!(output.into_inner().is_empty());
        }
        Ok(())
    }
}
