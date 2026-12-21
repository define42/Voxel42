use glam::{IVec3, ivec3};

/// Upright slopes share the cube grid. Corners join two perpendicular ramps.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Shape {
    Cube = 0,
    Ramp = 1,
    Inner = 2,
    Outer = 3,
}

impl Shape {
    pub const ALL: [Self; 4] = [Self::Cube, Self::Ramp, Self::Inner, Self::Outer];
}

/// Packed voxel shared by chunks, saves and the network. All fields are
/// validated at construction so air has a single representation.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(transparent)]
pub struct Block(u32);

impl Block {
    // IDs are stable and independent of the order of the hotbar.
    pub const AIR: Self = Self(0);
    pub const GRASS: Self = Self(1);
    pub const STONE: Self = Self(2);
    pub const WOOD: Self = Self(3);
    pub const AMBER: Self = Self(4);
    pub const CRYSTAL: Self = Self(5);
    pub const BRICK: Self = Self(6);
    pub const SOIL: Self = Self(7);
    pub const RED: Self = Self(8);
    pub const MOSS: Self = Self(9);
    pub const SAND: Self = Self(10);

    // Each shape has a fixed range of ten material IDs. Air is always zero.
    const MATERIALS: u16 = 10;
    pub const MATERIAL_COUNT: usize = Self::MATERIALS as usize + 1;
    pub const COUNT: usize = Self::MATERIALS as usize * Shape::ALL.len() + 1;
    pub const PALETTE: [Self; 6] = [
        Self::GRASS,
        Self::STONE,
        Self::WOOD,
        Self::AMBER,
        Self::CRYSTAL,
        Self::BRICK,
    ];

    const STATE_SHIFT: u32 = 16;
    const ORIENTATION_SHIFT: u32 = 21;
    const FIELD_MASK: u32 = 0x1f;

    pub const fn new(id: u16, state: u8, orientation: u8) -> Option<Self> {
        if state > Self::FIELD_MASK as u8
            || orientation >= 24
            || (id == 0 && (state != 0 || orientation != 0))
            || (id > Self::MATERIALS
                && id < Self::COUNT as u16
                && (orientation >= 16 || !orientation.is_multiple_of(4)))
        {
            return None;
        }
        Some(Self(
            id as u32
                | ((state as u32) << Self::STATE_SHIFT)
                | ((orientation as u32) << Self::ORIENTATION_SHIFT),
        ))
    }

    /// Reject nonzero reserved bits, unused rotations and metadata on air.
    pub const fn from_raw(value: u32) -> Option<Self> {
        let block = Self(value);
        if value >> 26 != 0 {
            return None;
        }
        Self::new(block.id(), block.state(), block.orientation())
    }

    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn id(self) -> u16 {
        self.0 as u16
    }

    pub const fn state(self) -> u8 {
        ((self.0 >> Self::STATE_SHIFT) & Self::FIELD_MASK) as u8
    }

    pub const fn orientation(self) -> u8 {
        ((self.0 >> Self::ORIENTATION_SHIFT) & Self::FIELD_MASK) as u8
    }

    pub const fn kind(self) -> Self {
        Self(self.id() as u32)
    }

    pub const fn is_air(self) -> bool {
        self.0 == 0
    }

    pub const fn is_known(self) -> bool {
        (self.id() as usize) < Self::COUNT
    }

    pub fn is_editable(self) -> bool {
        self.is_air() || Self::PALETTE.contains(&self.material())
    }

    pub const fn shape(self) -> Shape {
        if self.id() <= Self::MATERIALS || !self.is_known() {
            return Shape::Cube;
        }
        Shape::ALL[((self.id() - 1) / Self::MATERIALS) as usize]
    }

    /// Base cube for texture and inventory lookups. Preserve unknown IDs.
    pub const fn material(self) -> Self {
        Self((self.id() - self.shape() as u16 * Self::MATERIALS) as u32)
    }

    pub const fn with_shape(self, shape: Shape) -> Option<Self> {
        if self.is_air() || !self.is_known() {
            return None;
        }
        let id = self.material().id() + shape as u16 * Self::MATERIALS;
        Self::new(id, self.state(), self.orientation())
    }

    /// Heights at NW, NE, SE and SW (north = -Z). The high end of a ramp
    /// faces north at rotation 0. Both corners join north and east ramps.
    pub fn heights(self) -> [u8; 4] {
        let mut corners = match self.shape() {
            Shape::Cube => return [u8::from(!self.is_air()); 4],
            Shape::Ramp => [1, 1, 0, 0],
            Shape::Inner => [1, 1, 1, 0],
            Shape::Outer => [0, 1, 0, 0],
        };
        corners.rotate_right(usize::from(self.orientation() / 4));
        corners
    }

    /// Select a terrain piece from its four shared corner heights. Alternating
    /// high and low corners are saddles, which no single piece can represent.
    pub fn from_heights(material: Self, heights: [u8; 4]) -> Option<Self> {
        if !material.is_known() || material.is_air() {
            return None;
        }
        let shape = match heights.iter().filter(|&&h| h == 1).count() {
            0 if heights == [0; 4] => return Some(Self::AIR),
            1 => Shape::Outer,
            2 => Shape::Ramp,
            3 => Shape::Inner,
            4 => Shape::Cube,
            _ => return None,
        };
        let kind = material.material().with_shape(shape)?;
        [0, 4, 8, 12].into_iter().find_map(|orientation| {
            let block = Self::new(kind.id(), material.state(), orientation)?;
            (block.heights() == heights).then_some(block)
        })
    }

    /// Height above the bottom face at local X and Z in the unit square.
    pub fn surface_height(self, x: f32, z: f32) -> f32 {
        let (north, east) = match self.orientation() / 4 {
            0 => (1. - z, x),
            1 => (x, z),
            2 => (z, 1. - x),
            _ => (1. - x, 1. - z),
        };
        match self.shape() {
            Shape::Cube => {
                if self.is_air() {
                    0.
                } else {
                    1.
                }
            }
            Shape::Ramp => north,
            Shape::Inner => north.max(east),
            Shape::Outer => north.min(east),
        }
    }

    /// Rotate a local axis into world space. The front is local -Z.
    /// Orientation = 4 * facing + clockwise quarter turns viewed from the front.
    pub fn rotate(self, local: IVec3) -> IVec3 {
        let [x, y, z] = local.to_array();
        let (x, y) = match self.orientation() % 4 {
            0 => (x, y),
            1 => (-y, x),
            2 => (-x, -y),
            _ => (y, -x),
        };
        match self.orientation() / 4 {
            0 => ivec3(x, y, z),   // north
            1 => ivec3(-z, y, x),  // east
            2 => ivec3(-x, y, -z), // south
            3 => ivec3(z, y, -x),  // west
            4 => ivec3(x, -z, y),  // up
            _ => ivec3(x, z, -y),  // down
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn packed_layout_keeps_all_three_fields_independent() {
        assert_eq!(size_of::<Block>(), 4);
        assert_eq!(size_of::<crate::Chunk>(), 16 * 1024);
        assert_eq!(Block::default().raw(), 0);
        assert_eq!(Block::from_raw(0), Some(Block::AIR));
        for id in [1, 3, 10, 0x8000, u16::MAX] {
            for state in 0..32 {
                for orientation in 0..24 {
                    let block = Block::new(id, state, orientation).unwrap();
                    let raw = u32::from(id) | u32::from(state) << 16 | u32::from(orientation) << 21;
                    assert_eq!(block.raw(), raw);
                    assert_eq!(Block::from_raw(raw), Some(block));
                    assert_eq!(block.kind().raw(), u32::from(id));
                    assert_eq!(
                        (block.id(), block.state(), block.orientation()),
                        (id, state, orientation)
                    );
                    assert_eq!(block.is_known(), id <= 10);
                    assert_eq!(block.is_editable(), id <= 6);
                }
            }
        }
    }

    #[test]
    fn shapes_have_unique_ids_and_match_their_rotated_surface() {
        let mut ids = HashSet::new();
        for id in 1..=Block::MATERIALS {
            for shape in Shape::ALL {
                let base = Block::new(id, 31, 0).unwrap();
                let block = base.with_shape(shape).unwrap();
                assert!(ids.insert(block.id()));
                assert_eq!(block.shape(), shape);
                assert_eq!(block.material(), base.kind());
                assert_eq!(block.with_shape(Shape::Cube), Some(base));
                assert_eq!(block.is_editable(), id <= 6);
                for orientation in [0, 4, 8, 12] {
                    let b = Block::new(block.id(), 31, orientation).unwrap();
                    assert_eq!(Block::from_raw(b.raw()), Some(b));
                    let heights = [(0., 0.), (1., 0.), (1., 1.), (0., 1.)]
                        .map(|(x, z)| b.surface_height(x, z) as u8);
                    assert_eq!(b.heights(), heights);
                    if shape != Shape::Cube {
                        assert_eq!(Block::from_heights(base, heights), Some(b));
                    }
                }
            }
        }
        assert_eq!(ids.len() + 1, Block::COUNT);
    }

    #[test]
    fn slopes_are_upright_and_saddles_are_not_corner_pieces() {
        for shape in [Shape::Ramp, Shape::Inner, Shape::Outer] {
            let slope = Block::GRASS.with_shape(shape).unwrap();
            for orientation in 0..24 {
                assert_eq!(
                    Block::from_raw(slope.raw() | orientation << 21).is_some(),
                    matches!(orientation, 0 | 4 | 8 | 12)
                );
            }
        }
        for invalid in [[0, 1, 0, 1], [1, 0, 1, 0], [1, 2, 0, 0]] {
            assert_eq!(Block::from_heights(Block::STONE, invalid), None);
        }
        assert_eq!(Block::from_heights(Block::GRASS, [0; 4]), Some(Block::AIR));
        assert_eq!(Block::from_heights(Block::SAND, [1; 4]), Some(Block::SAND));
    }

    #[test]
    fn invalid_fields_are_rejected_without_truncation() {
        assert!(Block::new(1, 32, 0).is_none());
        assert!(Block::new(1, 0, 32).is_none());
        for orientation in 24..32 {
            assert!(Block::from_raw(1 | orientation << 21).is_none());
        }
        for bit in 16..32 {
            assert!(Block::from_raw(1 << bit).is_none());
        }
        for bit in 26..32 {
            assert!(Block::from_raw(1 | 1 << bit).is_none());
        }
    }

    #[test]
    fn six_facings_and_four_rolls_are_distinct_cube_rotations() {
        use IVec3 as V;
        let fronts = [-V::Z, V::X, V::Z, -V::X, V::Y, -V::Y];
        let mut seen = HashSet::new();
        for orientation in 0..24 {
            let block = Block::new(3, 0, orientation).unwrap();
            let [x, y, z] = [V::X, V::Y, V::Z].map(|v| block.rotate(v));
            assert_eq!(x.cross(y), z);
            assert_eq!(-z, fronts[usize::from(orientation / 4)]);
            assert!(seen.insert((x, y, z)));
            let next_roll = orientation / 4 * 4 + (orientation + 1) % 4;
            assert_eq!(Block::new(3, 0, next_roll).unwrap().rotate(V::Y), -x);
        }
        assert_eq!(Block::WOOD.rotate(ivec3(1, 2, 3)), ivec3(1, 2, 3));
    }
}
