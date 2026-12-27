use super::*;
use crate::package::safe_component;
use std::io;

fn word(row: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(row[i..i + 4].try_into().unwrap())
}

// RPF7 binary entries use raw DEFLATE. Resource entries already contain
// the compressed RSC stream, so preserve it for the normal garment reader.
pub(crate) fn read_clothing(
    input: &mut fs::File,
    root: &Path,
    entries_left: &mut usize,
    mut emit: impl FnMut(&Path, u64, &mut dyn Read) -> Result<()>,
) -> Result<()> {
    let length = input.metadata()?.len();
    let mut header = [0; 16];
    input.read_exact(&mut header)?;
    ensure!(word(&header, 0) == VERSION, "Expected an RPF7 archive");
    ensure!(
        matches!(word(&header, 12), OPEN | 0),
        "Encrypted RPF archives are unsupported"
    );
    let count = word(&header, 4) as usize;
    let names_len = word(&header, 8) as usize;
    ensure!(
        count > 0 && count <= *entries_left && names_len <= 32 << 20,
        "Invalid or oversized RPF directory"
    );
    *entries_left -= count;
    let end = (16 + 16 * count + names_len) as u64;
    ensure!(end <= length, "Truncated RPF directory");
    let mut table = vec![0; count * 16];
    let mut names = vec![0; names_len];
    input.read_exact(&mut table)?;
    input.read_exact(&mut names)?;
    let rows = table.as_chunks::<16>().0;
    ensure!(word(&rows[0], 4) == DIRECTORY, "Missing RPF root");
    let mut seen = vec![false; count];
    seen[0] = true;
    let mut queue = vec![(0, root.to_owned(), 0)];
    while let Some((index, dir, depth)) = queue.pop() {
        let row = &rows[index];
        let start = word(row, 8) as usize;
        let n = word(row, 12) as usize;
        ensure!(
            depth < 64 && start <= count && n <= count - start,
            "Invalid RPF directory range or depth"
        );
        for i in start..start + n {
            crate::progress::checkpoint()?;
            ensure!(!seen[i], "Repeated RPF entry");
            seen[i] = true;
            let row = &rows[i];
            let directory = word(row, 4) == DIRECTORY;
            let offset = if directory {
                word(row, 0)
            } else {
                word(row, 0) & 0xffff
            };
            let tail = names
                .get(offset as usize..)
                .context("Invalid RPF name offset")?;
            let len = tail
                .iter()
                .take(256)
                .position(|&b| b == 0)
                .context("Invalid RPF name")?;
            let name = std::str::from_utf8(&tail[..len])?;
            ensure!(safe_component(name), "Unsafe RPF name {name}");
            let path = dir.join(name);
            if directory {
                queue.push((i, path, depth + 1));
                continue;
            }
            if !crate::package::clothing::supported(&path) {
                continue;
            }
            let sector = word(row, 4) >> 8;
            let resource = sector & RESOURCE_OFFSET_BIT != 0;
            let pos = u64::from(sector & !RESOURCE_OFFSET_BIT) * SECTOR;
            ensure!(pos >= end && pos <= length, "Invalid RPF offset for {name}");
            input.seek(SeekFrom::Start(pos))?;
            let stored = word(row, 2) & 0xffffff;
            if resource {
                let mut head = [0; 16];
                input.read_exact(&mut head)?;
                let size = if stored == LARGE_RESOURCE {
                    let size = u32::from_le_bytes([head[7], head[14], head[5], head[2]]);
                    head[..4].copy_from_slice(b"RSC7");
                    let version = ((word(row, 8) >> 28) << 4) | (word(row, 12) >> 28);
                    head[4..8].copy_from_slice(&version.to_le_bytes());
                    head[8..].copy_from_slice(&row[8..]);
                    size
                } else {
                    stored
                };
                ensure!(
                    size >= 16 && u64::from(size) <= length - pos,
                    "Invalid resource length for {name}"
                );
                let mut data =
                    io::Cursor::new(head).chain(Read::by_ref(input).take(u64::from(size) - 16));
                emit(&path, size.into(), &mut data)?;
            } else {
                ensure!(
                    word(row, 12) == 0,
                    "Encrypted RPF entry {name} is unsupported"
                );
                let size = u64::from(word(row, 8));
                let packed = if stored == 0 { size } else { stored.into() };
                ensure!(packed <= length - pos, "Truncated RPF entry {name}");
                let mut data = Read::by_ref(input).take(packed);
                if stored == 0 {
                    emit(&path, size, &mut data)?;
                } else {
                    emit(&path, size, &mut flate2::read::DeflateDecoder::new(data))?;
                }
            }
        }
    }
    ensure!(seen.iter().all(|v| *v), "Unreachable RPF entries");
    Ok(())
}
