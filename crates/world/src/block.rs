use glam::{IVec3, ivec3};

/// The three slope profiles each come in full, lower-half and upper-half
/// forms. The two shallow pieces together rise one block in two cells.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Shape {
    Cube = 0,
    Ramp = 1,
    Inner = 2,
    Outer = 3,
    LowRamp = 4,
    LowInner = 5,
    LowOuter = 6,
    HighRamp = 7,
    HighInner = 8,
    HighOuter = 9,
}

impl Shape {
    pub const ALL: [Self; 10] = [
        Self::Cube,
        Self::Ramp,
        Self::Inner,
        Self::Outer,
        Self::LowRamp,
        Self::LowInner,
        Self::LowOuter,
        Self::HighRamp,
        Self::HighInner,
        Self::HighOuter,
    ];

    /// Only assigned shape codes can cross a save or network boundary.
    pub const fn from_code(code: u8) -> Option<Self> {
        if (code as usize) < Self::ALL.len() {
            Some(Self::ALL[code as usize])
        } else {
            None
        }
    }

    const fn allows_orientation(self, orientation: u8) -> bool {
        match self {
            Self::Cube => orientation < 24,
            _ => {
                orientation < 16
                    && (orientation.is_multiple_of(4)
                        || (self.is_shallow() && orientation % 4 == 2))
            }
        }
    }

    pub const fn profile(self) -> Self {
        match self {
            Self::Cube => Self::Cube,
            Self::Ramp | Self::LowRamp | Self::HighRamp => Self::Ramp,
            Self::Inner | Self::LowInner | Self::HighInner => Self::Inner,
            Self::Outer | Self::LowOuter | Self::HighOuter => Self::Outer,
        }
    }

    pub const fn is_shallow(self) -> bool {
        matches!(
            self,
            Self::LowRamp
                | Self::LowInner
                | Self::LowOuter
                | Self::HighRamp
                | Self::HighInner
                | Self::HighOuter
        )
    }

    const fn shallow(self, upper: bool) -> Option<Self> {
        match (self, upper) {
            (Self::Ramp, false) => Some(Self::LowRamp),
            (Self::Inner, false) => Some(Self::LowInner),
            (Self::Outer, false) => Some(Self::LowOuter),
            (Self::Ramp, true) => Some(Self::HighRamp),
            (Self::Inner, true) => Some(Self::HighInner),
            (Self::Outer, true) => Some(Self::HighOuter),
            _ => None,
        }
    }

    const fn scale(self, height: f32) -> f32 {
        match self {
            Self::LowRamp | Self::LowInner | Self::LowOuter => 0.5 * height,
            Self::HighRamp | Self::HighInner | Self::HighOuter => 0.5 * height + 0.5,
            _ => height,
        }
    }
}

/// Packed voxel shared by chunks, saves and the network. All fields are
/// validated at construction so air has a single representation.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(transparent)]
pub struct Block(u32);

impl Block {
    // One stable ID per material. The order of SOLIDS also defines the
    // renderer rows, independent of which materials are on the hotbar.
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
    pub const SNOW: Self = Self(11);
    pub const DRY_GRASS: Self = Self(12);
    pub const MUD: Self = Self(13);
    pub const NEEDLES: Self = Self(14);
    pub const LEAVES: Self = Self(15);
    pub const CACTUS: Self = Self(16);
    pub const ACACIA: Self = Self(17);
    pub const SANDSTONE: Self = Self(18);
    pub const SOLIDS: [Self; 18] = [
        Self::GRASS,
        Self::STONE,
        Self::WOOD,
        Self::AMBER,
        Self::CRYSTAL,
        Self::BRICK,
        Self::SOIL,
        Self::RED,
        Self::MOSS,
        Self::SAND,
        Self::SNOW,
        Self::DRY_GRASS,
        Self::MUD,
        Self::NEEDLES,
        Self::LEAVES,
        Self::CACTUS,
        Self::ACACIA,
        Self::SANDSTONE,
    ];

    pub const FLOWER: Self = Self(19);
    pub const MUSHROOM: Self = Self(20);
    pub const BUSH: Self = Self(21);
    pub const CROP: Self = Self(22);
    pub const LONG_GRASS: Self = Self(23);
    pub const PLANTS: [Self; 5] = [
        Self::FLOWER,
        Self::MUSHROOM,
        Self::BUSH,
        Self::CROP,
        Self::LONG_GRASS,
    ];

    // Players place springs. The solver computes the other flow states.
    pub const WATER: Self = Self(24);
    pub const SPRING: Self = Self(Self::WATER.0 | (1 << Self::STATE_SHIFT));
    pub const MATERIAL_COUNT: usize = 1 + Self::SOLIDS.len(); // Includes air.
    pub const COUNT: usize = Self::MATERIAL_COUNT + Self::PLANTS.len() + 1;
    pub const PALETTE: [Self; 12] = [
        Self::GRASS,
        Self::STONE,
        Self::WOOD,
        Self::AMBER,
        Self::CRYSTAL,
        Self::BRICK,
        Self::FLOWER,
        Self::MUSHROOM,
        Self::BUSH,
        Self::CROP,
        Self::LONG_GRASS,
        Self::SPRING,
    ];

    // ID: 0..15, state: 16..20, orientation: 21..25, shape: 26..31.
    const STATE_SHIFT: u32 = 16;
    const ORIENTATION_SHIFT: u32 = 21;
    const SHAPE_SHIFT: u32 = 26;
    const FIELD_MASK: u32 = 0x1f;

    pub const fn new(id: u16, state: u8, orientation: u8) -> Option<Self> {
        Self::shaped(id, state, orientation, Shape::Cube)
    }

    /// The same validation applies to new pieces, saved cells and network edits.
    pub const fn shaped(id: u16, state: u8, orientation: u8, shape: Shape) -> Option<Self> {
        let kind = Self(id as u32);
        if state > Self::FIELD_MASK as u8
            || !shape.allows_orientation(orientation)
            || (kind.is_plant() && (state > 3 || orientation != 0))
            || (kind.is_water() && (state > super::water::LAST_STATE || orientation != 0))
            || (kind.is_air() && (state != 0 || orientation != 0))
        {
            return None;
        }
        if !matches!(shape, Shape::Cube) && (!kind.is_known() || !kind.is_solid()) {
            return None;
        }
        Some(Self(
            id as u32
                | ((state as u32) << Self::STATE_SHIFT)
                | ((orientation as u32) << Self::ORIENTATION_SHIFT)
                | ((shape as u32) << Self::SHAPE_SHIFT),
        ))
    }

    pub const fn from_raw(value: u32) -> Option<Self> {
        let block = Self(value);
        let Some(shape) = Shape::from_code((value >> Self::SHAPE_SHIFT) as u8) else {
            return None;
        };
        Self::shaped(block.id(), block.state(), block.orientation(), shape)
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
        if self.is_water() {
            return self == Self::SPRING;
        }
        if self.is_plant() {
            return self.state() == 0;
        }
        self.is_air() || Self::PALETTE.contains(&self.material())
    }

    pub const fn shape(self) -> Shape {
        // Block's inner word is private. All constructors validate the index.
        Shape::ALL[(self.0 >> Self::SHAPE_SHIFT) as usize]
    }

    /// A material always keeps the same ID across every shape and pose.
    pub const fn material(self) -> Self {
        self.kind()
    }

    pub const fn with_shape(self, shape: Shape) -> Option<Self> {
        if self.is_air() || !self.is_known() {
            return None;
        }
        Self::shaped(self.id(), self.state(), self.orientation(), shape)
    }

    pub const fn with_orientation(self, orientation: u8) -> Option<Self> {
        Self::shaped(self.id(), self.state(), orientation, self.shape())
    }

    /// On shallow pieces a half turn of roll reflects the surface vertically.
    /// The direction of greatest thickness is unchanged.
    pub const fn inverted(self) -> bool {
        self.shape().is_shallow() && self.orientation() % 4 == 2
    }

    /// Binary thickness mask in NW, NE, SE, SW order, before scaling.
    pub fn heights(self) -> [u8; 4] {
        let mut corners = match self.shape().profile() {
            Shape::Cube => return [u8::from(self.is_solid()); 4],
            Shape::Ramp => [1, 1, 0, 0],
            Shape::Inner => [1, 1, 1, 0],
            Shape::Outer => [0, 1, 0, 0],
            _ => unreachable!(),
        };
        corners.rotate_right(usize::from(self.orientation() / 4));
        corners
    }

    /// Endpoints as seen from outside a vertical face, ordered left to right.
    pub fn edge_bounds(self, normal: IVec3) -> [[f32; 2]; 2] {
        self.bounds_at_corners()
            .map(|[nw, ne, se, sw]| match normal {
                IVec3::NEG_Z => [ne, nw],
                IVec3::X => [se, ne],
                IVec3::Z => [sw, se],
                IVec3::NEG_X => [nw, sw],
                _ => unreachable!(),
            })
    }

    /// Lower and upper surface heights at the four unit-square corners.
    pub fn bounds_at_corners(self) -> [[f32; 4]; 2] {
        let shape = self.shape();
        let thickness = self.heights().map(|h| shape.scale(f32::from(h)));
        if self.inverted() {
            [thickness.map(|h| 1. - h), [1.; 4]]
        } else {
            [[0.; 4], thickness]
        }
    }

    /// Select a terrain piece from its four shared corner heights. Alternating
    /// high and low corners are saddles, which no single piece can represent.
    pub fn from_heights(material: Self, heights: [u8; 4]) -> Option<Self> {
        if !material.is_known() || !material.is_solid() {
            return None;
        }
        let shape = match heights {
            [0, 0, 0, 0] => return Some(Self::AIR),
            [1, 1, 1, 1] => return Self::new(material.id(), material.state(), 0),
            _ => match heights.iter().filter(|&&h| h == 1).count() {
                1 => Shape::Outer,
                2 => Shape::Ramp,
                3 => Shape::Inner,
                _ => return None,
            },
        };
        [0, 4, 8, 12].into_iter().find_map(|orientation| {
            let block = Self::shaped(material.id(), material.state(), orientation, shape)?;
            (block.heights() == heights).then_some(block)
        })
    }

    /// Choose a half-rise piece from corner thicknesses in half blocks.
    /// Inverted pieces hang down from the top of their cell.
    pub fn from_shallow(material: Self, thickness: [u8; 4], inverted: bool) -> Option<Self> {
        if !material.is_known() || !material.is_solid() {
            return None;
        }
        let base = *thickness.iter().min()?;
        let high = *thickness.iter().max()?;
        match (base, high) {
            (0, 0) => return Some(Self::AIR),
            (2, 2) => return Self::new(material.id(), material.state(), 0),
            (0, 1) | (1, 2) => (),
            _ => return None,
        }
        let profile = Self::from_heights(material, thickness.map(|h| h - base))?;
        let shape = profile.shape().shallow(base == 1)?;
        Self::shaped(
            material.id(),
            material.state(),
            profile.orientation() + if inverted { 2 } else { 0 },
            shape,
        )
    }

    /// Vertical solid extent at a local X and Z in the unit square.
    pub fn thickness(self, x: f32, z: f32) -> f32 {
        let (north, east) = match self.orientation() / 4 {
            0 => (1. - z, x),
            1 => (x, z),
            2 => (z, 1. - x),
            _ => (1. - x, 1. - z),
        };
        let shape = self.shape();
        shape.scale(match shape.profile() {
            Shape::Cube => {
                if !self.is_solid() {
                    0.
                } else {
                    1.
                }
            }
            Shape::Ramp => north,
            Shape::Inner => north.max(east),
            Shape::Outer => north.min(east),
            _ => unreachable!(),
        })
    }

    pub fn surface_height(self, x: f32, z: f32) -> f32 {
        if self.inverted() {
            1.
        } else {
            self.thickness(x, z)
        }
    }

    pub fn bottom_height(self, x: f32, z: f32) -> f32 {
        if self.inverted() {
            1. - self.thickness(x, z)
        } else {
            0.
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
    fn cubes_keep_the_full_id_state_and_orientation_ranges() {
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
    fn every_solid_retains_its_id_and_matches_its_rotated_surface() {
        let mut values = HashSet::new();
        for material in Block::SOLIDS {
            let id = material.id();
            for shape in Shape::ALL {
                let base = Block::new(id, 31, 0).unwrap();
                let block = base.with_shape(shape).unwrap();
                assert!(block.is_known() && block.is_solid());
                assert_eq!(block.id(), id);
                assert_eq!(block.raw(), base.raw() | ((shape as u32) << 26));
                assert!(values.insert(block.raw()));
                assert_eq!(block.shape(), shape);
                assert_eq!(block.material(), base.kind());
                assert_eq!(block.with_shape(Shape::Cube), Some(base));
                assert_eq!(block.is_editable(), id <= 6);
                for orientation in [0, 4, 8, 12] {
                    let b = block.with_orientation(orientation).unwrap();
                    assert_eq!(Block::from_raw(b.raw()), Some(b));
                    if shape.is_shallow() {
                        let halves = b.bounds_at_corners()[1].map(|h| (2. * h) as u8);
                        assert_eq!(Block::from_shallow(base, halves, false), Some(b));
                        let inverse = Block::from_shallow(base, halves, true).unwrap();
                        assert_eq!(inverse, b.with_orientation(orientation + 2).unwrap());
                        assert_eq!(
                            inverse.bounds_at_corners(),
                            [halves.map(|h| 1. - f32::from(h) * 0.5), [1.; 4]]
                        );
                        for (x, z) in [(0., 0.), (0.25, 0.5), (1., 0.75), (1., 1.)] {
                            assert_eq!(b.bottom_height(x, z), 0.);
                            assert_eq!(inverse.surface_height(x, z), 1.);
                            assert_eq!(b.surface_height(x, z) + inverse.bottom_height(x, z), 1.);
                        }
                    } else {
                        let heights = [(0., 0.), (1., 0.), (1., 1.), (0., 1.)]
                            .map(|(x, z)| b.surface_height(x, z) as u8);
                        assert_eq!(b.heights(), heights);
                        if shape != Shape::Cube {
                            assert_eq!(Block::from_heights(base, heights), Some(b));
                        }
                    }
                }
            }
        }
        assert_eq!(values.len(), Block::SOLIDS.len() * Shape::ALL.len());
    }

    #[test]
    fn packed_fields_round_trip_independently_for_all_shapes() {
        let kinds = [Block::AIR]
            .into_iter()
            .chain(Block::SOLIDS)
            .chain(Block::PLANTS)
            .chain([Block::WATER]);
        assert_eq!(
            kinds.map(Block::id).collect::<Vec<_>>(),
            (0..Block::COUNT as u16).collect::<Vec<_>>()
        );
        for (code, shape) in Shape::ALL.into_iter().enumerate() {
            assert_eq!(shape as usize, code);
            assert_eq!(Shape::from_code(code as u8), Some(shape));
            for solid in Block::SOLIDS {
                for state in 0..32u8 {
                    for orientation in [0u8, 4, 8, 12] {
                        let raw = u32::from(solid.id())
                            | u32::from(state) << 16
                            | u32::from(orientation) << 21
                            | (code as u32) << 26;
                        let b = Block::from_raw(raw).unwrap();
                        assert_eq!(b.raw(), raw);
                        assert_eq!(
                            (b.material(), b.state(), b.orientation(), b.shape()),
                            (solid, state, orientation, shape)
                        );
                        assert_eq!(
                            Block::shaped(solid.id(), state, orientation, shape),
                            Some(b)
                        );
                        assert_eq!(
                            b.with_shape(Shape::Cube),
                            Block::new(solid.id(), state, orientation)
                        );
                    }
                }
            }
        }
        // A flipped shallow slope cannot silently lose its roll when the
        // new shape disallows it.
        let flipped = Block::shaped(4, 29, 14, Shape::HighOuter).unwrap();
        assert_eq!(flipped.with_shape(Shape::Outer), None);
        assert_eq!(
            flipped.with_shape(Shape::LowRamp).unwrap().orientation(),
            14
        );
        assert_eq!(flipped.with_orientation(16), None);
    }

    #[test]
    fn shallow_pairs_join_at_half_height_and_preserve_grid_alignment() {
        let low = Block::AMBER.with_shape(Shape::LowRamp).unwrap();
        let high = Block::AMBER.with_shape(Shape::HighRamp).unwrap();
        for x in [0., 0.5, 1.] {
            assert_eq!(low.surface_height(x, 1.), 0.);
            assert_eq!(low.surface_height(x, 0.), 0.5);
            assert_eq!(high.surface_height(x, 1.), 0.5);
            assert_eq!(high.surface_height(x, 0.), 1.);
        }
        for shape in Shape::ALL.into_iter().filter(|s| s.is_shallow()) {
            let piece = Block::WOOD.with_shape(shape).unwrap();
            for orientation in 0..32 {
                assert_eq!(
                    Block::from_raw(piece.raw() | orientation << 21).is_some(),
                    matches!(orientation, 0 | 2 | 4 | 6 | 8 | 10 | 12 | 14)
                );
            }
        }
        for invalid in [
            [1; 4],
            [2, 0, 0, 0],
            [1, 2, 1, 2],
            [1, 0, 1, 0],
            [2, 2, 3, 2],
        ] {
            assert_eq!(Block::from_shallow(Block::AMBER, invalid, false), None);
        }
    }

    #[test]
    fn full_rise_slopes_are_upright_and_saddles_are_not_corner_pieces() {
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
        // Reserved shape codes, including values with the top bit set,
        // must never fall back to a cube or wrap to a valid shape.
        for code in Shape::ALL.len() as u32..64 {
            assert_eq!(Shape::from_code(code as u8), None);
            assert!(Block::from_raw(1 | code << 26).is_none());
        }
        assert_eq!(Shape::from_code(64), None);
        for b in [Block::AIR, Block::WATER, Block::SPRING]
            .into_iter()
            .chain(Block::PLANTS)
        {
            for shape in Shape::ALL.into_iter().skip(1) {
                assert!(b.with_shape(shape).is_none());
                assert!(Block::from_raw(b.raw() | (shape as u32) << 26).is_none());
            }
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
