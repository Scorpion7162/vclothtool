use anyhow::{Result, bail, ensure};

// RSC7 stores the largest pages first. The low nibble scales every page.
fn page_ends(flags: u32) -> Vec<u64> {
    let fields: [(u32, u32); 9] = [
        (4, 1),
        (5, 3),
        (7, 15),
        (11, 63),
        (17, 127),
        (24, 1),
        (25, 1),
        (26, 1),
        (27, 1),
    ];
    let mut ends = Vec::new();
    let mut end = 0u64;
    for (index, (shift, mask)) in fields.into_iter().enumerate() {
        let size = (512u64 << (flags & 15)) << (8 - index);
        for _ in 0..((flags >> shift) & mask) {
            end += size;
            ends.push(end);
        }
    }
    ends
}

pub(super) fn allocate(
    flags: u32,
    used: usize,
    len: usize,
    max_size: usize,
) -> Result<(u32, usize, usize)> {
    let original = page_ends(flags);
    ensure!(len > 0, "Empty graphics allocation");
    ensure!(
        used as u64 <= original.last().copied().unwrap_or(0),
        "Graphics usage exceeds page capacity"
    );
    let aligned = (used as u64 + 511) & !511;
    for shift in (flags & 15)..=15 {
        let candidate = (flags & !15) | shift;
        let ends = page_ends(candidate);
        let Some(&total) = ends.last() else { break };
        if total > max_size as u64 {
            break;
        }
        // Existing blocks can share a larger page, but must never be split.
        if ends
            .iter()
            .take_while(|&&end| end < used as u64)
            .any(|end| original.binary_search(end).is_err())
        {
            continue;
        }
        let mut start = aligned;
        for end in ends {
            if end.saturating_sub(start) >= len as u64 {
                return Ok((candidate, total as usize, start as usize));
            }
            start = start.max(end);
        }
    }
    bail!("Graphics allocation does not fit within the RSC7 page and size limits")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growth_keeps_page_counts_and_version() -> Result<()> {
        let flags = 0xa0000000 | (2 << 17) | (1 << 26);
        assert_eq!(page_ends(flags), [8192, 16384, 17408]);
        // The remaining 15 KiB of the second enlarged page cannot fit 16 KiB.
        assert_eq!(
            allocate(flags, 17408, 16384, 69632)?,
            (flags | 2, 69632, 32768)
        );
        assert!(allocate(flags, 17408, 16384, 69631).is_err());
        Ok(())
    }

    #[test]
    fn successive_allocations_align_and_skip_page_tails() -> Result<()> {
        let flags = 2 << 17;
        let (grown, total, offset) = allocate(flags, 16384, 513, 32768)?;
        assert_eq!((grown, total, offset), (flags | 1, 32768, 16384));
        assert_eq!(
            allocate(grown, offset + 513, 1, total)?,
            (grown, total, 17408)
        );
        assert_eq!(allocate(flags, 7800, 1024, 16384)?, (flags, 16384, 8192));
        Ok(())
    }

    #[test]
    fn rejects_unrepresentable_allocations() {
        let flags = (1 << 27) | 15;
        assert!(allocate(flags, 1 << 24, 1, usize::MAX).is_err());
        assert!(allocate(flags, 0, usize::MAX, usize::MAX).is_err());
        assert!(allocate(0, 0, 1, usize::MAX).is_err());
        assert!(allocate(flags, usize::MAX, 1, usize::MAX).is_err());
        assert!(allocate(flags, 0, 0, usize::MAX).is_err());
    }
}
