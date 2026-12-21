//! Stable six-bit shape codes. Each slope family lists the straight piece,
//! inner corner and outer corner in that order. Segment numbers run uphill.
use super::Block;
use glam::{IVec3, Vec3, vec3};

macro_rules! shapes {
    ($($name:ident = $code:literal),+ $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[repr(u8)]
        pub enum Shape { $($name = $code),+ }
        impl Shape {
            pub const ALL: [Shape; 48] = [$(Self::$name),+];
        }
    };
}

shapes! {
    Cube = 0,
    Ramp = 1, Inner = 2, Outer = 3,
    LowRamp = 4, LowInner = 5, LowOuter = 6,
    HighRamp = 7, HighInner = 8, HighOuter = 9,
    QuarterRamp1 = 10, QuarterInner1 = 11, QuarterOuter1 = 12,
    QuarterRamp2 = 13, QuarterInner2 = 14, QuarterOuter2 = 15,
    QuarterRamp3 = 16, QuarterInner3 = 17, QuarterOuter3 = 18,
    QuarterRamp4 = 19, QuarterInner4 = 20, QuarterOuter4 = 21,
    SteepLowRamp = 22, SteepLowInner = 23, SteepLowOuter = 24,
    SteepHighRamp = 25, SteepHighInner = 26, SteepHighOuter = 27,
    QuarterSlab = 28, HalfSlab = 29, ThreeQuarterSlab = 30,
    RoundRamp = 31, RoundInner = 32, RoundOuter = 33,
    CoveRamp = 34, CoveInner = 35, CoveOuter = 36,
    Barrel = 37, Dome = 38, RoundCorner = 39,
    SCurveRamp = 40, SCurveInner = 41, SCurveOuter = 42,
    Channel = 43, Bowl = 44, Wave = 45, Saddle = 46, Vault = 47,
}

impl Shape {
    pub const fn from_code(code: u8) -> Option<Self> {
        if (code as usize) < Self::ALL.len() {
            Some(Self::ALL[code as usize])
        } else {
            None
        }
    }

    pub const fn can_flip(self) -> bool {
        self as u8 >= Self::LowRamp as u8
    }

    pub(super) const fn allows_orientation(self, orientation: u8) -> bool {
        match self {
            Self::Cube => orientation < 24,
            _ => {
                orientation < 16
                    && (orientation.is_multiple_of(4) || (self.can_flip() && orientation % 4 == 2))
            }
        }
    }

    /// The fold direction, independent of the vertical cross section.
    pub const fn profile(self) -> Self {
        match self as u8 {
            1..=27 | 31..=36 | 40..=42 => Self::ALL[1 + (self as usize - 1) % 3],
            0 | 28..=30 => Self::Cube,
            _ => Self::Ramp,
        }
    }

    pub const fn is_shallow(self) -> bool {
        matches!(self as u8, 4..=9)
    }

    pub const fn is_quarter(self) -> bool {
        matches!(self as u8, 10..=21)
    }

    pub const fn is_steep(self) -> bool {
        matches!(self as u8, 22..=27)
    }

    pub const fn is_slab(self) -> bool {
        matches!(self as u8, 28..=30)
    }

    pub const fn is_curved(self) -> bool {
        matches!(self as u8, 31..=47)
    }

    pub const fn subdivisions(self) -> usize {
        if self.is_curved() {
            8
        } else if self.is_steep() {
            2
        } else {
            1
        }
    }

    pub(super) const fn shallow(self, upper: bool) -> Option<Self> {
        match self {
            Self::Ramp | Self::Inner | Self::Outer => {
                Some(Self::ALL[self as usize + if upper { 6 } else { 3 }])
            }
            _ => None,
        }
    }

    // Only evaluated at lattice vertices for the curved families. All
    // consumers interpolate the same triangles between those samples.
    fn height(self, north: f32, east: f32) -> f32 {
        let t = match self.profile() {
            Self::Inner => north.max(east),
            Self::Outer => north.min(east),
            _ => north,
        };
        let arc = |r: f32| (1. - r * r).max(0.).sqrt();
        let arch = |v: f32| arc(2. * v - 1.);
        match self {
            Self::Cube => 1.,
            Self::Ramp | Self::Inner | Self::Outer => t,
            Self::LowRamp | Self::LowInner | Self::LowOuter => 0.5 * t,
            Self::HighRamp | Self::HighInner | Self::HighOuter => 0.5 * t + 0.5,
            Self::QuarterRamp1 | Self::QuarterInner1 | Self::QuarterOuter1 => 0.25 * t,
            Self::QuarterRamp2 | Self::QuarterInner2 | Self::QuarterOuter2 => 0.25 * (t + 1.),
            Self::QuarterRamp3 | Self::QuarterInner3 | Self::QuarterOuter3 => 0.25 * (t + 2.),
            Self::QuarterRamp4 | Self::QuarterInner4 | Self::QuarterOuter4 => 0.25 * (t + 3.),
            Self::SteepLowRamp | Self::SteepLowInner | Self::SteepLowOuter => (2. * t).min(1.),
            Self::SteepHighRamp | Self::SteepHighInner | Self::SteepHighOuter => {
                (2. * t - 1.).max(0.)
            }
            Self::QuarterSlab => 0.25,
            Self::HalfSlab => 0.5,
            Self::ThreeQuarterSlab => 0.75,
            Self::RoundRamp | Self::RoundInner | Self::RoundOuter => arc(1. - t),
            Self::CoveRamp | Self::CoveInner | Self::CoveOuter => 1. - arc(t),
            Self::Barrel => arch(north),
            Self::Dome => arch(north) * arch(east),
            Self::RoundCorner => arc(1. - north) * arc(1. - east),
            Self::SCurveRamp | Self::SCurveInner | Self::SCurveOuter => t * t * (3. - 2. * t),
            Self::Channel => 1. - 0.875 * arch(north),
            Self::Bowl => 1. - 0.875 * arch(north) * arch(east),
            Self::Wave => 0.5 + 4.5 * north * (1. - north) * (2. * north - 1.),
            Self::Saddle => 0.5 + 1.75 * ((north - 0.5).powi(2) - (east - 0.5).powi(2)),
            Self::Vault => 1. - 0.875 * arch(north).max(arch(east)),
        }
    }
}

impl Block {
    fn sample(self, x: f32, z: f32) -> f32 {
        if !self.is_solid() {
            return 0.;
        }
        let (north, east) = match self.orientation() / 4 {
            0 => (1. - z, x),
            1 => (x, z),
            2 => (z, 1. - x),
            _ => (1. - x, 1. - z),
        };
        self.shape().height(north, east)
    }

    // At a fold the diagonal must follow north == east. Symmetric
    // curved caps instead mirror the diagonal around both center lines.
    fn nw_se(self, x: usize, z: usize, n: usize) -> bool {
        if matches!(
            self.shape(),
            Shape::Dome | Shape::Bowl | Shape::Saddle | Shape::Vault
        ) {
            (x < n / 2) == (z < n / 2)
        } else {
            self.orientation() & 4 != 0
        }
    }

    /// Vertical thickness, measured from the supporting floor or ceiling.
    pub fn thickness(self, x: f32, z: f32) -> f32 {
        if !self.shape().is_curved() {
            return self.sample(x, z);
        }
        let n = self.shape().subdivisions();
        let local = |v: f32| {
            let v = v.clamp(0., 1.) * n as f32;
            let i = (v as usize).min(n - 1);
            (i, v - i as f32)
        };
        let ((i, u), (j, v)) = (local(x), local(z));
        let at = |a, b| self.sample((i + a) as f32 / n as f32, (j + b) as f32 / n as f32);
        if self.nw_se(i, j, n) {
            if u >= v {
                (1. - u) * at(0, 0) + (u - v) * at(1, 0) + v * at(1, 1)
            } else {
                (1. - v) * at(0, 0) + (v - u) * at(0, 1) + u * at(1, 1)
            }
        } else if u + v <= 1. {
            (1. - u - v) * at(0, 0) + u * at(1, 0) + v * at(0, 1)
        } else {
            (u + v - 1.) * at(1, 1) + (1. - u) * at(0, 1) + (1. - v) * at(1, 0)
        }
    }

    /// Upward winding in cell space. Y is thickness, even for flipped
    /// blocks. Include empty triangles so neighbors can close openings.
    pub fn for_each_triangle(self, steps: usize, mut emit: impl FnMut([Vec3; 3])) {
        debug_assert!(steps.is_power_of_two() && steps >= self.shape().subdivisions());
        let at = |i: usize, j: usize| {
            let x = i as f32 / steps as f32;
            let z = j as f32 / steps as f32;
            vec3(x, self.sample(x, z), z)
        };
        for z in 0..steps {
            let (mut nw, mut sw) = (at(0, z), at(0, z + 1));
            for x in 0..steps {
                let (ne, se) = (at(x + 1, z), at(x + 1, z + 1));
                if self.nw_se(x, z, steps) {
                    emit([nw, sw, se]);
                    emit([nw, se, ne]);
                } else {
                    emit([sw, se, ne]);
                    emit([sw, ne, nw]);
                }
                (nw, sw) = (ne, se);
            }
        }
    }

    /// Lower and upper bounds at a point along an edge, left to right
    /// as seen from outside the cell.
    pub fn edge_at(self, normal: IVec3, t: f32) -> [f32; 2] {
        let (x, z) = match normal {
            IVec3::NEG_Z => (1. - t, 0.),
            IVec3::X => (1., 1. - t),
            IVec3::Z => (t, 1.),
            IVec3::NEG_X => (0., t),
            _ => unreachable!(),
        };
        let h = self.thickness(x, z);
        if self.inverted() {
            [1. - h, 1.]
        } else {
            [0., h]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_piece_has_distinct_geometry_and_matches_its_triangles() {
        let mut unique = HashSet::new();
        for shape in Shape::ALL {
            let b = Block::STONE.with_shape(shape).unwrap();
            let samples: Vec<_> = (0..81)
                .map(|i| {
                    b.thickness((i % 9) as f32 / 8., (i / 9) as f32 / 8.)
                        .to_bits()
                })
                .collect();
            assert!(unique.insert(samples), "duplicate shape {shape:?}");
            for turn in [0, 4, 8, 12] {
                let upright = b.with_orientation(turn).unwrap();
                let mut area = 0.;
                upright.for_each_triangle(shape.subdivisions(), |[a, b, c]| {
                    let normal = (b - a).cross(c - a);
                    assert!(normal.y > 0.);
                    area += normal.y * 0.5;
                    // Sample both triangle interiors, not just lattice vertices.
                    for p in [a, b, c, a * 0.5 + b * 0.25 + c * 0.25] {
                        assert!((0.0..=1.0).contains(&p.y));
                        assert!(
                            (upright.thickness(p.x, p.z) - p.y).abs() < 1e-6,
                            "{shape:?} turn {turn} at {p}"
                        );
                        if shape.can_flip() {
                            let ceiling = upright.with_orientation(turn + 2).unwrap();
                            assert!(ceiling.inverted());
                            assert!((ceiling.bottom_height(p.x, p.z) + p.y - 1.).abs() < 1e-6);
                            assert_eq!(Block::from_raw(ceiling.raw()), Some(ceiling));
                        }
                    }
                });
                assert_eq!(area, 1.);
            }
        }
        assert_eq!(unique.len(), 48);
    }

    #[test]
    fn four_horizontal_or_two_vertical_segments_make_continuous_grades() {
        for profile in 0u8..3 {
            for turn in [0, 4, 8, 12] {
                let piece = |code: u8| {
                    Block::shaped(1, 0, turn, Shape::from_code(code + profile).unwrap()).unwrap()
                };
                for i in 0..=8 {
                    for j in 0..=8 {
                        let at = |b: Block| b.thickness(i as f32 / 8., j as f32 / 8.);
                        let t = at(piece(1));
                        for q in 0u8..4 {
                            assert_eq!(at(piece(10 + 3 * q)), (f32::from(q) + t) * 0.25);
                        }
                        let lower = at(piece(22));
                        let upper = at(piece(25));
                        assert_eq!(lower + upper, 2. * t);
                        assert!(upper == 0. || lower == 1.);
                    }
                }
            }
        }
    }

    #[test]
    fn slab_heights_and_arch_clearances() {
        for (i, shape) in [Shape::QuarterSlab, Shape::HalfSlab, Shape::ThreeQuarterSlab]
            .into_iter()
            .enumerate()
        {
            let h = (i + 1) as f32 / 4.;
            let b = Block::BRICK.with_shape(shape).unwrap();
            assert_eq!(b.bounds_at_corners(), [[0.; 4], [h; 4]]);
            assert_eq!(
                b.with_orientation(2).unwrap().bounds_at_corners(),
                [[1. - h; 4], [1.; 4]]
            );
        }
        let arch = Block::shaped(2, 0, 2, Shape::Channel).unwrap();
        assert_eq!(arch.bottom_height(0., 0.5), 0.875);
        assert_eq!(arch.bottom_height(1., 0.5), 0.875);
        assert_eq!(arch.bottom_height(0.5, 0.), 0.);
        let vault = arch.with_shape(Shape::Vault).unwrap();
        assert_eq!(vault.bottom_height(0.5, 0.), 0.875);
        assert_eq!(vault.bottom_height(0., 0.), 0.);
    }
}
