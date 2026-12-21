/// Packs rectangles from the top down, keeping track of the lower edge of what is there.
///
/// Takes the place of `imstb_rectpack.h`. Rectangles are never moved, so an area can become
/// larger while it is in use.
#[derive(Clone, Debug)]
pub(super) struct Skyline {
    size: [u32; 2],
    /// From left to right, without gaps.
    segments: Vec<Segment>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Segment {
    x: u32,
    /// Everything above is taken.
    y: u32,
    width: u32,
}

impl Skyline {
    pub fn new(size: [u32; 2]) -> Self {
        Self {
            size,
            segments: vec![Segment {
                x: 0,
                y: 0,
                width: size[0],
            }],
        }
    }

    /// Adds space on the right and at the bottom.
    pub fn grow(&mut self, size: [u32; 2]) {
        debug_assert!(size[0] >= self.size[0] && size[1] >= self.size[1]);
        if size[0] > self.size[0] {
            self.segments.push(Segment {
                x: self.size[0],
                y: 0,
                width: size[0] - self.size[0],
            });
        }
        self.size = size;
    }

    /// The area that is taken, including what cannot be reached any more.
    pub fn used_area(&self) -> u64 {
        self.segments
            .iter()
            .map(|s| u64::from(s.width) * u64::from(s.y))
            .sum()
    }

    /// Finds room for a rectangle as high up as possible.
    pub fn insert(&mut self, [width, height]: [u32; 2]) -> Option<[u32; 2]> {
        let mut best: Option<(u32, u32, usize)> = None;
        for (i, segment) in self.segments.iter().enumerate() {
            let Some(y) = self.fit(i, width) else {
                // The segments that follow are even further to the right.
                break;
            };
            // Of equally high places, the narrowest leaves the most useful space.
            let candidate = (y, segment.width, i);
            if y + height <= self.size[1] && best.is_none_or(|best| candidate < best) {
                best = Some(candidate);
            }
        }
        let (y, _, first) = best?;
        let x = self.segments[first].x;
        self.raise(first, x + width, y + height);
        Some([x, y])
    }

    /// The highest position for something that starts at the left of a segment.
    fn fit(&self, first: usize, width: u32) -> Option<u32> {
        let right = self.segments[first].x + width;
        if right > self.size[0] {
            return None;
        }
        self.segments[first..]
            .iter()
            .take_while(|s| s.x < right)
            .map(|s| s.y)
            .max()
    }

    /// Lowers the edge to `y` from a segment's left up to `right`.
    fn raise(&mut self, first: usize, right: u32, y: u32) {
        let x = self.segments[first].x;
        let last = self.segments[first..].partition_point(|s| s.x + s.width <= right) + first;
        if let Some(partial) = self.segments.get_mut(last)
            && partial.x < right
        {
            partial.width -= right - partial.x;
            partial.x = right;
        }
        let width = right - x;
        self.segments.splice(first..last, [Segment { x, y, width }]);
        // Segments of the same height are one.
        if self.segments.get(first + 1).is_some_and(|s| s.y == y) {
            self.segments[first].width += self.segments.remove(first + 1).width;
        }
        if first > 0 && self.segments[first - 1].y == y {
            self.segments[first - 1].width += self.segments.remove(first).width;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Packs until it is full and returns what was placed.
    fn fill(skyline: &mut Skyline, seed: u32) -> Vec<([u32; 2], [u32; 2])> {
        let mut placed = Vec::new();
        let mut random = seed;
        loop {
            random = random.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let size = [3 + (random >> 16) % 14, 5 + (random >> 24) % 16];
            match skyline.insert(size) {
                Some(position) => placed.push((position, size)),
                None => return placed,
            }
        }
    }

    fn check(skyline: &Skyline, placed: &[([u32; 2], [u32; 2])]) {
        let [width, height] = skyline.size;
        let mut taken = vec![false; (width * height) as usize];
        for &([x, y], [w, h]) in placed {
            assert!(x + w <= width && y + h <= height);
            for row in y..y + h {
                for column in x..x + w {
                    let cell = &mut taken[(row * width + column) as usize];
                    assert!(!*cell, "({column}, {row}) is used twice");
                    *cell = true;
                }
            }
        }
        let mut x = 0;
        for segment in &skyline.segments {
            assert_eq!(segment.x, x);
            assert!(segment.width > 0);
            x += segment.width;
        }
        assert_eq!(x, width);
    }

    #[test]
    fn rectangles_do_not_overlap_and_waste_little() {
        for seed in 1..20 {
            let mut skyline = Skyline::new([256, 256]);
            let mut placed = fill(&mut skyline, seed);
            check(&skyline, &placed);
            let area: u32 = placed.iter().map(|(_, [w, h])| w * h).sum();
            let used = f64::from(area) / (256.0 * 256.0);
            assert!(used > 0.8, "only {used:.2} of the area is used");

            // Nothing moves when there is more room.
            for size in [[256, 512], [512, 512]] {
                skyline.grow(size);
                placed.extend(fill(&mut skyline, seed + 100));
                check(&skyline, &placed);
            }
        }
    }

    #[test]
    fn exact_fit() {
        let mut skyline = Skyline::new([10, 10]);
        assert_eq!(skyline.insert([11, 1]), None);
        assert_eq!(skyline.insert([1, 11]), None);
        assert_eq!(skyline.insert([10, 10]), Some([0, 0]));
        assert_eq!(skyline.used_area(), 100);
        assert_eq!(skyline.insert([1, 1]), None);
    }
}
