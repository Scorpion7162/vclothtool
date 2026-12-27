use super::GRID;

#[derive(Clone, Copy)]
struct Rect {
    min: [usize; 2],
    end: [usize; 2],
}

impl Rect {
    fn size(self) -> [usize; 2] {
        [self.end[0] - self.min[0], self.end[1] - self.min[1]]
    }

    fn overlaps(self, other: Self) -> bool {
        (0..2).all(|axis| self.min[axis] < other.end[axis] && other.min[axis] < self.end[axis])
    }

    fn include(&mut self, other: Self) {
        for axis in 0..2 {
            self.min[axis] = self.min[axis].min(other.min[axis]);
            self.end[axis] = self.end[axis].max(other.end[axis]);
        }
    }
}

pub(super) struct Layout {
    size: [usize; 2],
    forward: Vec<Option<[usize; 2]>>,
    inverse: Vec<Option<[usize; 2]>>,
}

impl Layout {
    pub(super) fn size(&self) -> [usize; 2] {
        self.size
    }

    pub(super) fn project(&self, uv: [f32; 2]) -> [f32; 2] {
        let grid = uv.map(|value| value * GRID as f32);
        let cell = grid.map(|value| value.floor() as usize);
        let Some([x, y]) = (cell[0] < GRID && cell[1] < GRID)
            .then(|| self.forward[cell[1] * GRID + cell[0]])
            .flatten()
        else {
            return uv;
        };
        [
            (x as f32 + grid[0] - cell[0] as f32) / self.size[0] as f32,
            (y as f32 + grid[1] - cell[1] as f32) / self.size[1] as f32,
        ]
    }

    pub(super) fn source(&self, [x, y]: [usize; 2]) -> Option<[usize; 2]> {
        if x >= self.size[0] || y >= self.size[1] {
            return None;
        }
        self.inverse[y * self.size[0] + x]
    }
}

pub(super) fn plan(occupied: &[bool]) -> Option<Layout> {
    if occupied.len() != GRID * GRID
        || (0..GRID).any(|i| {
            occupied[i]
                || occupied[(GRID - 1) * GRID + i]
                || occupied[i * GRID]
                || occupied[i * GRID + GRID - 1]
        })
    {
        return None;
    }

    let mut remaining = occupied.to_vec();
    let mut rects: Vec<Rect> = Vec::new();
    let mut stack = Vec::new();
    for start in 0..remaining.len() {
        if !remaining[start] {
            continue;
        }
        let min = [start % GRID, start / GRID];
        let mut rect = Rect {
            min,
            end: min.map(|v| v + 1),
        };
        remaining[start] = false;
        stack.push(start);
        while let Some(index) = stack.pop() {
            let min = [index % GRID, index / GRID];
            rect.include(Rect {
                min,
                end: min.map(|v| v + 1),
            });
            for neighbor in [index - 1, index + 1, index - GRID, index + GRID] {
                if remaining[neighbor] {
                    remaining[neighbor] = false;
                    stack.push(neighbor);
                }
            }
        }

        // Enlarging a box can create overlaps with boxes already examined.
        while let Some(index) = rects.iter().position(|other| rect.overlaps(*other)) {
            rect.include(rects.swap_remove(index));
        }
        rects.push(rect);
    }
    if rects.len() < 2 {
        return None;
    }

    let origin = [
        rects.iter().map(|rect| rect.min[0]).min()?,
        rects.iter().map(|rect| rect.min[1]).min()?,
    ];
    let mut best: Vec<_> = rects
        .iter()
        .map(|rect| [rect.min[0] - origin[0], rect.min[1] - origin[1]])
        .collect();
    let mut size = [
        rects.iter().map(|rect| rect.end[0]).max()? - origin[0],
        rects.iter().map(|rect| rect.end[1]).max()? - origin[1],
    ];

    // Try every shelf length along both axes. Keep the smallest crop found,
    // with the original arrangement as a candidate that is guaranteed to fit.
    let mut order: Vec<_> = (0..rects.len()).collect();
    let mut positions = vec![[0; 2]; rects.len()];
    for along in 0..2 {
        let across = 1 - along;
        order.sort_unstable_by_key(|&index| {
            let rect = rects[index];
            let dims = rect.size();
            (
                std::cmp::Reverse(dims[across]),
                std::cmp::Reverse(dims[along]),
                rect.min,
            )
        });
        let minimum = rects.iter().map(|rect| rect.size()[along]).max()?;
        for limit in minimum..=GRID {
            let (mut cursor, mut shelf_start, mut shelf_depth) = (0, 0, 0);
            let mut crop = [0; 2];
            for &index in &order {
                let dims = rects[index].size();
                if cursor + dims[along] > limit {
                    shelf_start += shelf_depth;
                    cursor = 0;
                    shelf_depth = 0;
                }
                positions[index][along] = cursor;
                positions[index][across] = shelf_start;
                cursor += dims[along];
                shelf_depth = shelf_depth.max(dims[across]);
                crop[along] = crop[along].max(cursor);
                crop[across] = shelf_start + shelf_depth;
            }
            if crop[across] <= GRID && crop[0] * crop[1] < size[0] * size[1] {
                size = crop;
                best.copy_from_slice(&positions);
            }
        }
    }

    let mut forward = vec![None; GRID * GRID];
    let mut inverse = vec![None; size[0] * size[1]];
    for (rect, [left, top]) in rects.into_iter().zip(best) {
        for y in rect.min[1]..rect.end[1] {
            for x in rect.min[0]..rect.end[0] {
                let packed = [left + x - rect.min[0], top + y - rect.min[1]];
                forward[y * GRID + x] = Some(packed);
                inverse[packed[1] * size[0] + packed[0]] = Some([x, y]);
            }
        }
    }
    Some(Layout {
        size,
        forward,
        inverse,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_edges_and_single_region() {
        assert!(plan(&[]).is_none());
        let mut occupied = vec![false; GRID * GRID];
        occupied[GRID + 1] = true;
        assert!(plan(&occupied).is_none());
        for edge in [1, GRID, 2 * GRID - 1, (GRID - 1) * GRID + 1] {
            occupied[edge] = true;
            assert!(plan(&occupied).is_none());
            occupied[edge] = false;
        }
    }

    #[test]
    fn overlapping_component_boxes_form_one_region() {
        let mut occupied = vec![false; GRID * GRID];
        for i in 3..=8 {
            occupied[3 * GRID + i] = true;
            occupied[i * GRID + 3] = true;
        }
        occupied[6 * GRID + 6] = true;
        assert!(plan(&occupied).is_none());
    }

    #[test]
    fn packs_disjoint_rectangles_and_preserves_fractional_offsets() {
        let mut occupied = vec![false; GRID * GRID];
        for [x, y] in [[3, 5], [4, 5], [90, 70], [91, 70]] {
            occupied[y * GRID + x] = true;
        }
        let layout = plan(&occupied).unwrap();
        let size = layout.size();
        assert_eq!(size[0] * size[1], 4);
        for [x, y] in [[3, 5], [4, 5], [90, 70], [91, 70]] {
            let uv = [
                (x as f32 + 0.25) / GRID as f32,
                (y as f32 + 0.75) / GRID as f32,
            ];
            let packed = layout.project(uv);
            let cells = [packed[0] * size[0] as f32, packed[1] * size[1] as f32];
            assert_eq!(
                layout.source(cells.map(|v| v.floor() as usize)),
                Some([x, y])
            );
            assert_eq!(cells.map(|v| v.fract()), [0.25, 0.75]);
        }
        assert_eq!(layout.source([size[0], 0]), None);
        assert_eq!(layout.source([0, size[1]]), None);
    }
}
