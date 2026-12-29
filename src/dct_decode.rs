use anyhow::{Context, Result, bail, ensure};
use rmp::decode as mp;
use serde_json::{Map, Value};
use std::io::{BufRead, Read};

const MAX_BYTES: usize = 256 * 1024 * 1024;
const MAX_BLOCKS: usize = 65_536;
const MAX_NODES: usize = 12_000_000;

fn check_container(header: &[u8]) -> Result<()> {
    ensure!(
        !header.starts_with(b"DCTF"),
        "Durty 4 DCTF files cannot be opened directly. Choose a Durty 3 backup saved in version 5, or use From FiveM resource to import a built pack."
    );
    Ok(())
}

// Saves and native packages share the MessagePack-CSharp Lz4BlockArray
// envelope. Stream saves too, so compressed and expanded copies of the
// entire project never need to coexist with the parsed tree.
pub(super) fn decode_file(file: std::fs::File) -> Result<Value> {
    let input = std::io::BufReader::new(file).take(MAX_BYTES as u64 + 1);
    let mut stream = BlockStream::open(input, MAX_BYTES as u64)?;
    let value = decode_project(&mut stream)?;
    ensure!(stream.file.limit() > 0, "Durty project exceeds 256 MiB");
    Ok(value)
}

#[cfg(test)]
pub(super) fn decode(bytes: &[u8]) -> Result<Value> {
    ensure!(bytes.len() <= MAX_BYTES, "Durty project exceeds 256 MiB");
    decode_project(BlockStream::open(bytes, MAX_BYTES as u64)?)
}

fn decode_project(stream: impl Read) -> Result<Value> {
    let mut input = std::io::BufReader::new(stream);
    let mut budget = MAX_NODES;
    let value = parse(&mut input, 0, &mut budget)?;
    ensure!(
        input.fill_buf()?.is_empty() && value.is_object(),
        "Expected a single project map"
    );
    Ok(value)
}

// Build only one tree. Never reserve memory from an unchecked container length.
fn parse(input: &mut impl BufRead, depth: usize, budget: &mut usize) -> Result<Value> {
    ensure!(depth <= 48 && *budget > 0, "Project data is too complex");
    *budget -= 1;
    let marker = *input
        .fill_buf()?
        .first()
        .context("Truncated project value")?;
    Ok(match marker {
        0x80..=0x8f | 0xde | 0xdf => {
            let count = mp::read_map_len(input)?;
            let mut object = Map::new();
            for _ in 0..count {
                let key = match parse(input, depth + 1, budget)? {
                    Value::String(key) => key,
                    Value::Number(n) if n.is_i64() || n.is_u64() => n.to_string(),
                    _ => bail!("Invalid Durty project key"),
                };
                let value = parse(input, depth + 1, budget)?;
                ensure!(object.insert(key, value).is_none(), "Duplicate project key");
            }
            Value::Object(object)
        }
        0x90..=0x9f | 0xdc | 0xdd => {
            let count = mp::read_array_len(input)?;
            let mut values = Vec::new();
            for _ in 0..count {
                values.push(parse(input, depth + 1, budget)?);
            }
            Value::Array(values)
        }
        0xa0..=0xbf | 0xd9..=0xdb => {
            let len = mp::read_str_len(input)?;
            ensure!(len as usize <= MAX_BYTES, "Oversized project string");
            let mut value = String::new();
            ensure!(
                input.take(len as u64).read_to_string(&mut value)? == len as usize,
                "Truncated project string"
            );
            Value::String(value)
        }
        0xc0 => {
            mp::read_nil(input)?;
            Value::Null
        }
        0xc2 | 0xc3 => Value::Bool(mp::read_bool(input)?),
        0xca => Value::from(mp::read_f32(input)?),
        0xcb => Value::from(mp::read_f64(input)?),
        0xc7..=0xc9 | 0xd4..=0xd8 => {
            let meta = mp::read_ext_meta(input)?;
            ensure!(
                meta.typeid == -1 && matches!(meta.size, 4 | 8 | 12),
                "Unsupported project extension"
            );
            input.read_exact(&mut [0; 12][..meta.size as usize])?;
            Value::Null
        }
        0xcf => Value::from(mp::read_u64(input)?),
        _ => {
            let n: i64 = mp::read_int(input)?;
            Value::from(n)
        }
    })
}

// Durty v1 packages use the same C# block envelope as project files. Binary
// assets follow the metadata. Decode one block at a time, even for large packs.
struct BlockStream<R> {
    file: R,
    compressed: Vec<u8>,
    sizes: std::vec::IntoIter<usize>,
    current: std::io::Cursor<Vec<u8>>,
}
impl<R: BufRead> BlockStream<R> {
    fn open(mut file: R, max_expanded: u64) -> Result<Self> {
        check_container(file.fill_buf()?)?;
        let count = mp::read_array_len(&mut file)? as usize;
        ensure!(
            (2..=MAX_BLOCKS + 1).contains(&count),
            "Invalid package block count"
        );
        let meta = mp::read_ext_meta(&mut file)?;
        ensure!(
            meta.typeid == 98 && meta.size as usize <= MAX_BLOCKS * 9,
            "Unsupported package encoding"
        );
        let mut lengths = file.by_ref().take(meta.size as u64);
        let mut sizes = Vec::new();
        let mut total = 0u64;
        for _ in 1..count {
            let size: u32 = mp::read_int(&mut lengths)?;
            total += u64::from(size);
            ensure!(
                size > 0 && size as usize <= MAX_BYTES && total <= max_expanded,
                "Package exceeds extraction limit"
            );
            sizes.push(size as usize);
        }
        ensure!(lengths.limit() == 0, "Unexpected package lengths");
        Ok(Self {
            file,
            compressed: Vec::new(),
            sizes: sizes.into_iter(),
            current: std::io::Cursor::default(),
        })
    }
    fn next_block(&mut self) -> Result<()> {
        crate::progress::checkpoint()?;
        if let Some(size) = self.sizes.next() {
            let len = mp::read_bin_len(&mut self.file)? as usize;
            ensure!(
                len <= lz4_flex::block::get_maximum_output_size(size),
                "Invalid compressed block length"
            );
            self.compressed.clear();
            self.file
                .by_ref()
                .take(len as u64)
                .read_to_end(&mut self.compressed)?;
            ensure!(self.compressed.len() == len, "Truncated package block");
            let block = self.current.get_mut();
            block.resize(size, 0);
            ensure!(
                lz4_flex::block::decompress_into(&self.compressed, block)? == size,
                "Package block size mismatch"
            );
            self.current.set_position(0);
        } else {
            ensure!(self.file.fill_buf()?.is_empty(), "Unexpected package data");
        }
        Ok(())
    }
}
impl<R: BufRead> Read for BlockStream<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.current.fill_buf()?.is_empty() {
            self.next_block().map_err(std::io::Error::other)?;
        }
        self.current.read(out)
    }
}

pub(super) fn package(
    file: std::fs::File,
    mut select: impl FnMut(
        &mut Value,
    ) -> Result<Option<std::collections::HashMap<String, std::path::PathBuf>>>,
) -> Result<Value> {
    let mut stream = std::io::BufReader::new(BlockStream::open(
        std::io::BufReader::new(file),
        16u64 << 30,
    )?);
    let mut input = stream.by_ref().take(MAX_BYTES as u64);
    let fields = mp::read_map_len(&mut input)?;
    let mut budget = MAX_NODES;
    let mut data = Map::new();
    for i in 0..fields {
        let key = parse(&mut input, 1, &mut budget)?;
        let key = key.as_str().context("Invalid Durty package key")?;
        if key == "AppearanceItemsData" {
            ensure!(
                i + 1 == fields && data.get("Version") == Some(&Value::from(1)),
                "Unsupported Durty package version or layout"
            );
            let mut save = Value::Object(data);
            let count = mp::read_map_len(&mut input)?;
            ensure!(count <= 3_000_000, "Too many package assets");
            let Some(mut targets) = select(&mut save)? else {
                return Ok(save);
            };
            for n in 0..count {
                crate::progress::checkpoint()?;
                if n % 64 == 0 {
                    crate::progress::report(format_args!(
                        "Reading package asset {} of {count}",
                        n + 1
                    ));
                }
                let len = mp::read_str_len(&mut stream)? as usize;
                ensure!(len <= 128, "Invalid package asset ID");
                let mut id = [0; 128];
                stream.read_exact(&mut id[..len])?;
                let id = std::str::from_utf8(&id[..len])?.to_ascii_lowercase();
                let size = mp::read_bin_len(&mut stream)? as u64;
                let mut bytes = stream.by_ref().take(size);
                if let Some(dest) = targets.remove(&id) {
                    std::io::copy(&mut bytes, &mut std::fs::File::create_new(dest)?)?;
                } else {
                    std::io::copy(&mut bytes, &mut std::io::sink())?;
                }
                ensure!(bytes.limit() == 0, "Truncated package asset");
            }
            ensure!(
                targets.is_empty(),
                "Missing {} referenced package assets",
                targets.len()
            );
            ensure!(
                stream.fill_buf()?.is_empty(),
                "Unexpected data after package assets"
            );
            return Ok(save);
        }
        ensure!(
            data.insert(key.to_owned(), parse(&mut input, 1, &mut budget)?)
                .is_none(),
            "Duplicate Durty package key"
        );
    }
    bail!("Missing package assets")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn project(inner: &[u8]) -> Vec<u8> {
        let block = lz4_flex::block::compress(inner);
        let mut bytes = vec![0x92, 0xc7, 3, 98, 0xcd];
        bytes.extend((inner.len() as u16).to_be_bytes());
        bytes.push(0xc6);
        bytes.extend((block.len() as u32).to_be_bytes());
        bytes.extend(block);
        bytes
    }

    #[test]
    fn identifies_dctf_before_parsing_legacy_blocks() {
        let header = b"DCTF\x02\x01";
        let error = decode(header).unwrap_err().to_string();
        assert!(error.contains("DCTF") && error.contains("From FiveM resource"));
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), header).unwrap();
        let result = super::package(file.reopen().unwrap(), |_| Ok(None));
        assert_eq!(result.unwrap_err().to_string(), error);
    }

    #[test]
    fn reads_named_map_integer_keys_and_timestamp() {
        let raw = b"\x82\xa9ClothData\x91\x81\x02\xa3hat\xa4time\xd6\xff\0\0\0\0";
        let bytes = project(raw);
        assert_eq!(
            decode(&bytes).unwrap(),
            serde_json::json!({"ClothData":[{"2":"hat"}],"time":null})
        );
        for end in 0..bytes.len() {
            assert!(decode(&bytes[..end]).is_err());
        }
    }

    #[test]
    fn streams_split_values_and_rejects_trailing_bytes() -> Result<()> {
        // Split a UTF-8 character between compressed blocks.
        let mut bytes = vec![0x93, 0xc7, 2, 98, 5, 1];
        for part in [&b"\x81\xa1x\xa2\xc3"[..], &b"\xa9"[..]] {
            let block = lz4_flex::block::compress(part);
            bytes.extend([0xc4, block.len() as u8]);
            bytes.extend(block);
        }
        let file = tempfile::NamedTempFile::new()?;
        std::fs::write(file.path(), &bytes)?;
        assert_eq!(decode_file(file.reopen()?)?["x"], "\u{e9}");
        bytes.push(0);
        std::fs::write(file.path(), &bytes)?;
        assert!(decode_file(file.reopen()?).is_err());
        Ok(())
    }

    #[test]
    fn nesting_limit_accepts_depth_48_and_rejects_depth_49() {
        // The map is at depth zero. Its value is a chain of single-item arrays.
        let nested = |arrays| {
            let mut raw = b"\x81\xa1x".to_vec();
            raw.extend(std::iter::repeat_n(0x91, arrays));
            raw.push(0xc0);
            project(&raw)
        };
        assert!(decode(&nested(47)).is_ok());
        assert_eq!(
            decode(&nested(48)).unwrap_err().to_string(),
            "Project data is too complex"
        );
    }

    #[test]
    fn rejects_malformed_containers_and_size_mismatches() {
        assert!(decode(&project(&[0xdf, 255, 255, 255, 255])).is_err());
        assert!(decode(&project(&[0x80, 0x80])).is_err());
        assert!(decode(&[0x92, 0xc7, 5, 98, 0xce, 255, 255, 255, 255, 0xc4, 0]).is_err());
        let mut bytes = project(&[0x80]);
        bytes[6] = 2;
        assert!(decode(&bytes).is_err());
    }

    #[test]
    #[ignore = "requires the local Durty v5 reference projects"]
    fn local_v5_projects() -> Result<()> {
        for (key, expected) in [("VCLOTH_DCT_SINGLE", 1), ("VCLOTH_DCT_PROJECT", 1448)] {
            let project = decode(&std::fs::read(std::env::var(key)?)?)?;
            assert_eq!(project["SaveVersion"], 5);
            assert_eq!(project["ClothData"].as_array().unwrap().len(), expected);
        }
        Ok(())
    }
}
