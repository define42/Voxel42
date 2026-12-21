use glam::{IVec3, ivec3};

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

    pub const COUNT: usize = Self::SAND.id() as usize + 1;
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
        self.is_air() || Self::PALETTE.contains(&self.kind())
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
