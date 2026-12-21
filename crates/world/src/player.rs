use crate::{Block, HORIZONTAL_LIMIT, MAX_Y, MIN_Y, Shape, World};
use glam::{I64Vec3, Vec3};

/// An exact voxel address and a fraction in [0, 1) on each axis. Even a
/// double cannot distinguish adjacent blocks at the far ends of an i64 world.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Position {
    pub block: I64Vec3,
    pub offset: Vec3,
}

impl From<Vec3> for Position {
    // For positions close to spawn. Never convert a distant block to floats.
    fn from(value: Vec3) -> Self {
        Self::new(I64Vec3::ZERO, value)
    }
}

impl Position {
    pub fn is_valid(self) -> bool {
        let horizontal = -HORIZONTAL_LIMIT..=HORIZONTAL_LIMIT;
        horizontal.contains(&self.block.x)
            && horizontal.contains(&self.block.z)
            // Standing and jumping on the highest block is legal.
            && (MIN_Y..=MAX_Y + 4).contains(&self.block.y)
            && self.offset.cmpge(Vec3::ZERO).all()
            && self.offset.cmplt(Vec3::ONE).all()
    }

    pub fn relative_to(self, origin: I64Vec3) -> Vec3 {
        self.block.saturating_sub(origin).as_vec3() + self.offset
    }

    pub fn new(block: I64Vec3, local: Vec3) -> Self {
        let delta = local.floor();
        // Tiny negative offsets may round up to exactly 1 when normalized.
        let offset = local - delta;
        let carry = offset.floor();
        Self {
            block: block + delta.as_i64vec3() + carry.as_i64vec3(),
            offset: offset - carry,
        }
    }
}

// Body extents relative to the center of the player's feet, in blocks.
const MAX: Vec3 = Vec3::new(0.3, 1.8, 0.3);

const EPS: f32 = 1e-5;
const STEP_HEIGHT: f32 = 0.25;

// The free surface is level, but the bed may rise through it within a cell.
// Use the same local column for the camera, feet and buoyancy.
fn water_interval(world: &World, cell: I64Vec3, offset: Vec3) -> std::ops::Range<f32> {
    let surface = world.water_height(cell);
    if surface == 0. {
        return 0.0..0.0;
    }
    let bed = world.get(cell).surface_height(offset.x, offset.z);
    bed..surface
}

pub fn in_water(world: &World, p: Position) -> bool {
    water_interval(world, p.block, p.offset).contains(&p.offset.y)
}

#[derive(Clone, Copy)]
struct Bounds {
    min: Vec3,
    max: Vec3,
}

// On each triangle the signed distance to its plane is linear along a
// segment. Its extrema are at the ends or a crossing with a grid line or
// one of the two possible diagonals. Extra crossings are harmless.
fn crosses_grid(a: Vec3, b: Vec3, steps: usize, mut visit: impl FnMut(Vec3) -> bool) -> bool {
    let lines = |p: Vec3| [p.x, p.z, p.x + p.z, p.x - p.z].map(|v| v * steps as f32);
    for (u, v) in lines(a).into_iter().zip(lines(b)) {
        let first = u.min(v).floor() as i32 + 1;
        let end = u.max(v).ceil() as i32;
        for i in first..end {
            if visit(a.lerp(b, (i as f32 - u) / (v - u))) {
                return true;
            }
        }
    }
    false
}

impl Bounds {
    /// Columns touched by the body, excluding mere contact along a grid line.
    fn footprint(self, feet: Vec3) -> impl Iterator<Item = I64Vec3> {
        let lo = (feet + self.min + EPS).floor().as_i64vec3();
        let hi = (feet + self.max - EPS).floor().as_i64vec3();
        (lo.x..=hi.x).flat_map(move |x| (lo.z..=hi.z).map(move |z| I64Vec3::new(x, 0, z)))
    }

    /// Vertical interval of the solid inside the footprint. A zero-length
    /// interval means no contact, e.g. beside the upper half of a steep ramp.
    fn interval(self, block: Block, feet: Vec3) -> [f32; 2] {
        if block.shape() == Shape::Cube {
            return [0., 1.];
        }
        let lo = (feet + self.min).clamp(Vec3::ZERO, Vec3::ONE);
        let hi = (feet + self.max).clamp(Vec3::ZERO, Vec3::ONE);
        // Slabs, straight grades and their corners are monotone in both axes.
        let mut thickness = block
            .thickness(lo.x, lo.z)
            .max(block.thickness(hi.x, lo.z))
            .max(block.thickness(lo.x, hi.z))
            .max(block.thickness(hi.x, hi.z));
        if block.shape().is_curved() && thickness < 1. {
            // A rounded crown can peak between all four corners. Clipping
            // triangles to a rectangle adds two more kinds of vertex: mesh
            // samples inside the footprint and mesh edges crossing its rim.
            let steps = block.shape().subdivisions();
            let n = steps as f32;
            let interior = |a: f32, b: f32| (a * n).floor() as i32 + 1..(b * n).ceil() as i32;
            for x in interior(lo.x, hi.x) {
                for z in interior(lo.z, hi.z) {
                    thickness = thickness.max(block.thickness(x as f32 / n, z as f32 / n));
                }
            }
            for corner in [lo.with_x(hi.x), lo.with_z(hi.z)] {
                for end in [lo, hi] {
                    if thickness < 1. {
                        crosses_grid(corner, end, steps, |p| {
                            thickness = thickness.max(block.thickness(p.x, p.z));
                            thickness >= 1.
                        });
                    }
                }
            }
        }
        if block.inverted() {
            [1. - thickness, 1.]
        } else {
            [0., thickness]
        }
    }
}

#[derive(Clone)]
pub struct Player {
    pub feet: Position,
    pub grounded: bool,
    vertical_speed: f32,
    bounds: Bounds,
}

impl Player {
    pub fn new(feet: impl Into<Position>) -> Self {
        Self::with_dimensions(feet.into(), MAX.x, MAX.y)
    }

    /// Center the player on a solid cell with clear headroom. The uphill
    /// edge of the footprint can be higher than the middle of a ramp.
    pub fn standing_on(world: &World, cell: I64Vec3) -> Self {
        let mut player = Self::new(Position::new(cell, Vec3::new(0.5, 1., 0.5)));
        player.grounded = player.move_vertical(world, -1.);
        player
    }

    /// The same swept ramp and wall collision serves every grounded creature.
    pub(crate) fn with_dimensions(feet: Position, radius: f32, height: f32) -> Self {
        Self {
            feet,
            bounds: Bounds {
                min: Vec3::new(-radius, 0., -radius),
                max: Vec3::new(radius, height, radius),
            },
            grounded: false,
            vertical_speed: 0.0,
        }
    }

    pub fn eye(&self) -> Position {
        Position::new(self.feet.block, self.feet.offset + Vec3::Y * 1.62)
    }

    /// Blocks touching the outside of the body are safe to place.
    pub fn overlaps(&self, block: I64Vec3) -> bool {
        let feet = self.feet.relative_to(block);
        feet.cmpgt(-self.bounds.max).all() && feet.cmplt(Vec3::ONE - self.bounds.min).all()
    }

    pub fn overlaps_block(&self, cell: I64Vec3, block: Block) -> bool {
        if !block.is_solid() || !self.overlaps(cell) {
            return false;
        }
        let feet = self.feet.relative_to(cell);
        let [bottom, top] = self.bounds.interval(block, feet);
        bottom < top && feet.y < top - EPS && feet.y + self.bounds.max.y > bottom + EPS
    }

    /// Advance by `dt` seconds with a world-space movement input of length 0..1.
    pub fn step(&mut self, world: &World, movement: Vec3, jump: bool, sprint: bool, dt: f32) {
        self.swim_step(world, movement, jump, false, sprint, dt);
    }

    // Measure the wet length of the body at its center, including shallow
    // flows. Using the feet's block as the origin keeps this exact far away.
    fn immersion(&self, world: &World) -> f32 {
        let feet = self.feet.offset.y;
        let head = feet + self.bounds.max.y;
        let mut depth = 0.;
        for layer in 0..head.ceil() as i64 {
            let cell = self.feet.block + I64Vec3::Y * layer;
            let wet = water_interval(world, cell, self.feet.offset);
            let base = layer as f32;
            depth += ((base + wet.end).min(head) - (base + wet.start).max(feet)).max(0.);
        }
        depth
    }

    /// Hold jump for an upward stroke or descend to dive. At rest buoyancy
    /// balances gravity with the eyes a third of a block above the water.
    pub fn swim_step(
        &mut self,
        world: &World,
        movement: Vec3,
        jump: bool,
        descend: bool,
        sprint: bool,
        dt: f32,
    ) {
        if dt <= 0.0 {
            return;
        }
        const FLOAT_DEPTH: f32 = 1.3;
        let speed = if sprint { 7.5 } else { 4.5 };
        let swim_speed = if sprint { 3.6 } else { 2.5 };
        let motion = movement.with_y(0.0).clamp_length_max(1.0);
        let stroke = if descend {
            -4.
        } else if jump {
            2.5
        } else {
            0.
        };
        if self.grounded && jump && self.immersion(world) < FLOAT_DEPTH {
            self.vertical_speed = 8.0;
        }

        // Even at terminal speed the leading face travels less than one block
        // per substep, so a thin floor cannot be skipped on a slow frame.
        let steps = (dt * 60.0).ceil() as u32;
        let h = dt / steps as f32;
        for _ in 0..steps {
            let displaced = self.immersion(world) / FLOAT_DEPTH;
            let wet = displaced.min(1.);
            let velocity = motion * (speed + (swim_speed - speed) * wet);
            let buoyancy = 24. * (displaced - 1.);
            let drag = 8. * wet * (stroke - self.vertical_speed);
            self.vertical_speed = (self.vertical_speed + (buoyancy + drag) * h).max(-42.);
            let rising = self.vertical_speed > 0.;
            // Leave the ground before moving horizontally during a jump. On
            // descent, move onto the next slope first so we can follow it down.
            if rising {
                self.grounded = false;
                if self.move_vertical(world, self.vertical_speed * h) {
                    self.vertical_speed = 0.;
                }
            }
            let moved_x = self.move_horizontal(world, 0, velocity.x * h);
            let moved_z = self.move_horizontal(world, 2, velocity.z * h);
            if !rising {
                self.grounded = self.move_vertical(world, self.vertical_speed * h);
                if self.grounded {
                    self.vertical_speed = 0.;
                }
            }
            // Kick off a bank when swimming into it at the surface. The next
            // substep still sweeps the head and feet against the actual shore.
            if jump && !descend && displaced > 0. && displaced <= 1. && !(moved_x && moved_z) {
                self.vertical_speed = 8.;
            }
        }
    }

    fn move_horizontal(&mut self, world: &World, axis: usize, delta: f32) -> bool {
        if delta == 0. {
            return true;
        }
        // Split at the leading edge's next half-cell plane. This completes
        // the first layer of a steep ramp before entering its upper wedge,
        // and any ordinary ramp before testing the next cell's vertical face.
        let edge = self.feet.offset[axis]
            + if delta > 0. {
                self.bounds.max[axis]
            } else {
                self.bounds.min[axis]
            };
        let edge = 2. * edge;
        let to_edge = (if delta > 0. {
            edge.ceil()
        } else {
            edge.floor()
        } - edge)
            * 0.5;
        let mut remaining = delta;
        if to_edge != 0. && to_edge.abs() < delta.abs() {
            if !self.try_horizontal(world, axis, to_edge) {
                return false;
            }
            remaining -= to_edge;
        }
        self.try_horizontal(world, axis, remaining)
    }

    fn try_horizontal(&mut self, world: &World, axis: usize, delta: f32) -> bool {
        let start = self.feet.offset;
        let mut end = start;
        end[axis] += delta;
        let step = if self.grounded { STEP_HEIGHT } else { 0. };
        // Curves can change height quickly. Include the whole next layer
        // when checking headroom, then test entry against the actual profile.
        let mut floor = f32::NEG_INFINITY;
        let mut support = I64Vec3::ZERO;
        let mut ceiling = f32::INFINITY;
        let lo = if self.grounded || start.y < EPS {
            -1
        } else {
            0
        };
        let hi = (start.y + self.bounds.max.y + 1. - EPS).floor() as i64;
        for column in self.bounds.footprint(end) {
            for y in lo..=hi {
                let cell = column.with_y(y);
                let block = world.get(self.feet.block + cell);
                if !block.is_solid() {
                    continue;
                }
                let base = cell.as_vec3();
                let [bottom, top] = self.bounds.interval(block, end - base);
                if bottom == top {
                    continue;
                }
                let head = start.y + self.bounds.max.y - EPS;
                // Compare against the final head height after following the
                // floor. The ceiling and floor can descend together.
                if base.y + bottom >= head
                    || (block.inverted()
                        && base.y + self.bounds.interval(block, start - base)[0] >= head)
                {
                    ceiling = ceiling.min(base.y + bottom);
                    continue;
                }
                let top = base.y + top;
                // A grounded walker can step up one quarter block. Measure
                // the lip at entry, before climbing any slope beyond it.
                // Scale the horizontal grid tolerance by the steepest possible
                // rise of one triangle, as when following a descent below.
                if top > start.y + step + EPS
                    && (self.vertical_speed > 0.
                        || base.y + self.bounds.interval(block, start - base)[1]
                            > start.y + step + EPS * block.shape().subdivisions() as f32)
                {
                    return false;
                }
                if top > floor {
                    floor = top;
                    support = cell;
                }
            }
        }
        if floor >= start.y - step - EPS
            || (self.grounded
                && floor.is_finite()
                && self.follows_descent(world, end, axis, support))
        {
            end.y = floor;
        }
        if end.y + self.bounds.max.y > ceiling + EPS {
            return false;
        }
        self.feet = Position::new(self.feet.block, end);
        true
    }

    // At a step between slopes the total drop includes travel along both
    // slopes. Measure only the gap when the trailing foot leaves its support.
    fn follows_descent(&self, world: &World, end: Vec3, axis: usize, support: I64Vec3) -> bool {
        let start = self.feet.offset;
        let y = if start.y < EPS { -1 } else { 0 };
        let next = world.get(self.feet.block + support);
        self.bounds.footprint(start).any(|column| {
            let cell = column.with_y(y);
            let b = world.get(self.feet.block + cell);
            if !b.is_solid() {
                return false;
            }
            let base = cell.as_vec3();
            let [lo, hi] = self.bounds.interval(b, start - base);
            if lo == hi || (base.y + hi - start.y).abs() > EPS {
                return false;
            }
            if cell == support {
                return true; // Following the same continuous surface.
            }
            let mut edge = end;
            edge[axis] = end[axis].clamp(
                base[axis] - self.bounds.max[axis],
                base[axis] + 1. - self.bounds.min[axis],
            );
            let old = base.y + self.bounds.interval(b, edge - base)[1];
            let new = support.y as f32 + self.bounds.interval(next, edge - support.as_vec3())[1];
            old - new <= STEP_HEIGHT + EPS * b.shape().subdivisions() as f32
        })
    }

    fn move_vertical(&mut self, world: &World, delta: f32) -> bool {
        let start = self.feet.offset;
        let mut end = start + Vec3::Y * delta;
        let mut contact = false;
        // Sweep every layer crossed by the leading face. A thin wedge may
        // be crossed entirely before the head or feet reach the next cell.
        let rising = delta > 0.;
        let edge = if rising { self.bounds.max.y } else { 0. };
        let lo = (start.y.min(end.y) + edge).floor() as i64;
        let hi = (start.y.max(end.y) + edge).floor() as i64;
        for column in self.bounds.footprint(start) {
            for y in lo..=hi {
                let cell = column.with_y(y);
                let block = world.get(self.feet.block + cell);
                if !block.is_solid() {
                    continue;
                }
                let [bottom, top] = self.bounds.interval(block, start - cell.as_vec3());
                if bottom == top {
                    continue;
                }
                if rising {
                    let limit = y as f32 + bottom - edge;
                    if limit <= end.y && limit >= start.y - EPS {
                        end.y = limit;
                        contact = true;
                    }
                } else {
                    let limit = y as f32 + top;
                    if limit >= end.y && limit <= start.y + EPS {
                        end.y = limit;
                        contact = true;
                    }
                }
            }
        }
        self.feet = Position::new(self.feet.block, end);
        contact
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub block: I64Vec3,
    /// Adjacent placement direction. Sloping tops use +Y, sloping undersides
    /// use -Y and rays starting inside a solid use zero.
    pub normal: I64Vec3,
}

/// Test the ray segment inside one nonempty cell, including ridges between
/// two clear endpoints.
fn hit_face(block: Block, entry: I64Vec3, a: Vec3, b: Vec3) -> Option<I64Vec3> {
    if block.is_plant() {
        // Only the occupied part of a plant is selectable. A ray beside a
        // seedling can still reach its supporting soil or the wall behind it.
        let r = block.plant_radius();
        let lo = Vec3::new(0.5 - r, 0., 0.5 - r);
        let hi = Vec3::new(0.5 + r, block.plant_height(), 0.5 + r);
        let (mut begin, mut end) = (0.0_f32, 1.0_f32);
        let mut normal = entry;
        for i in 0..3 {
            let d = b[i] - a[i];
            if d.abs() < EPS {
                if a[i] < lo[i] || a[i] > hi[i] {
                    return None;
                }
                continue;
            }
            let t0 = (lo[i] - a[i]) / d;
            let t1 = (hi[i] - a[i]) / d;
            if t0.min(t1) > begin {
                begin = t0.min(t1);
                normal = I64Vec3::AXES[i] * if d > 0. { -1 } else { 1 };
            }
            end = end.min(t0.max(t1));
        }
        return (begin <= end).then_some(normal);
    }
    let inside = |p: Vec3| {
        let depth = if block.inverted() { 1. - p.y } else { p.y };
        let h = block.thickness(p.x.clamp(0., 1.), p.z.clamp(0., 1.));
        h > 0. && depth <= h + f32::EPSILON
    };
    if block.shape() == Shape::Cube || inside(a) {
        return Some(entry);
    }
    let face = if block.inverted() {
        I64Vec3::NEG_Y
    } else {
        I64Vec3::Y
    };
    let shape = block.shape();
    let folded = shape.subdivisions() > 1 || shape.profile() == Shape::Outer;
    (inside(b) || (folded && crosses_grid(a, b, shape.subdivisions(), inside))).then_some(face)
}

/// Building and digging reach the terrain through water.
pub fn raycast(
    world: &World,
    eye: impl Into<Position>,
    direction: Vec3,
    reach: f32,
) -> Option<Hit> {
    cast(world, eye.into(), direction, reach, Ray::Build)
}

/// Scoop the first standing cell or spring. Flow and small plants cannot
/// hide a source, but even a partial solid blocks the ray where it is filled.
pub fn raycast_water(
    world: &World,
    eye: impl Into<Position>,
    direction: Vec3,
    reach: f32,
) -> Option<Hit> {
    cast(world, eye.into(), direction, reach, Ray::Scoop)
}

/// Only the occupied parts of solid cells obstruct combat. The ray can pass
/// through plants, water, and the empty half of a sloped cell.
pub fn raycast_solid(
    world: &World,
    eye: impl Into<Position>,
    direction: Vec3,
    reach: f32,
) -> Option<Hit> {
    cast(world, eye.into(), direction, reach, Ray::Solid)
}

#[derive(Clone, Copy, PartialEq)]
enum Ray {
    Build,
    Scoop,
    Solid,
}

/// Traverse the voxel grid in order of distance to the next grid plane.
fn cast(world: &World, eye: Position, direction: Vec3, reach: f32, ray: Ray) -> Option<Hit> {
    if !reach.is_finite() || reach < 0.0 {
        return None;
    }
    let dir = direction.try_normalize()?;
    let mut block = eye.block;
    let mut normal = I64Vec3::ZERO;
    let step = dir.signum().as_i64vec3();
    let stride = dir.recip().abs();
    let mut next = Vec3::splat(f32::INFINITY);
    for axis in 0..3 {
        if dir[axis] != 0.0 {
            let plane = if dir[axis] > 0. { 1. } else { 0. };
            next[axis] = (plane - eye.offset[axis]) / dir[axis];
        }
    }
    let mut enter = 0.;
    loop {
        let axis = next.min_position();
        let voxel = world.get(block);
        if !voxel.is_air() {
            let origin = eye.relative_to(block);
            let a = origin + dir * enter;
            let b = origin + dir * next[axis].min(reach);
            if voxel.is_water() {
                if ray == Ray::Scoop && !voxel.is_flowing() {
                    let height = world.water_height(block);
                    if a.y.min(b.y) <= height {
                        // Picking up the water we're in is valid too. Use its
                        // top face because there is no entry plane in this case.
                        if a.y > height || normal == I64Vec3::ZERO {
                            normal = I64Vec3::Y;
                        }
                        return Some(Hit { block, normal });
                    }
                }
            } else if (ray == Ray::Build || voxel.is_solid())
                && let Some(normal) = hit_face(voxel, normal, a, b)
            {
                return (ray != Ray::Scoop).then_some(Hit { block, normal });
            }
        }
        enter = next[axis];
        if enter > reach {
            return None;
        }
        block[axis] = block[axis].checked_add(step[axis])?;
        next[axis] += stride[axis];
        normal = I64Vec3::ZERO;
        normal[axis] = -step[axis];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec3;

    #[test]
    fn immersion_and_scooping_follow_the_actual_waterline() {
        let origin = I64Vec3::new(1 << 60, -1, -(1 << 60));
        let mut world = World::default();
        world.set(origin - I64Vec3::Y, Block::STONE);
        world.set(origin, Block::WATER);
        world.set(origin + I64Vec3::Y, Block::SPRING);
        let at = |y| Position::new(origin, vec3(0.5, y, 0.5));
        assert!(in_water(&world, at(0.99)));
        assert!(in_water(&world, at(1.874)));
        assert!(!in_water(&world, at(1.875)));
        assert!(raycast_water(&world, at(2.5), Vec3::NEG_Y, 0.624).is_none());
        let hit = raycast_water(&world, at(2.5), Vec3::NEG_Y, 0.625).unwrap();
        assert_eq!(hit.block, origin + I64Vec3::Y);
        assert_eq!(hit.normal, I64Vec3::Y);
        let inside = raycast_water(&world, at(0.5), Vec3::X, 7.).unwrap();
        assert_eq!(world.edit_target(inside, Block::AIR), Some(origin));
        let bed = raycast(&world, at(2.5), Vec3::NEG_Y, 7.).unwrap();
        assert_eq!(bed.block, origin - I64Vec3::Y);
        assert_eq!(world.edit_target(bed, Block::BRICK), Some(origin));
    }

    #[test]
    fn a_sandy_shore_is_wet_only_between_the_bed_and_the_waterline() {
        let mut world = World::default();
        let bank = I64Vec3::new(1 << 60, 3, -(1 << 60) - 1);
        let at = |y, z| Position::new(bank, vec3(0.5, y, z));
        world.set(bank, Block::SAND.with_shape(Shape::Ramp).unwrap());
        world.set(bank + I64Vec3::Z, Block::WATER);
        // The ramp rises northwards, crossing the waterline at Z = 1/8.
        assert!(!in_water(&world, at(0.25 - EPS, 0.75)));
        assert!(in_water(&world, at(0.25, 0.75)));
        assert!(!in_water(&world, at(0.875, 0.75)));
        assert!(!in_water(&world, at(0.8, 0.0625)));
        assert_eq!(Player::new(at(0.5, 0.75)).immersion(&world), 0.375);
        assert_eq!(Player::new(at(0.875, 0.125)).immersion(&world), 0.);

        // A skim over the sand has no independently scoopable block.
        let eye = at(1.5, 0.75);
        assert!(raycast_water(&world, eye, Vec3::NEG_Y, 2.).is_none());
        assert_eq!(raycast(&world, eye, Vec3::NEG_Y, 2.).unwrap().block, bank);
        let source = raycast_water(&world, at(0.5, 0.75), Vec3::Z, 1.).unwrap();
        assert_eq!(source.block, bank + I64Vec3::Z);
    }

    #[test]
    fn immersion_over_submerged_corners_starts_at_the_folded_surface() {
        let mut world = World::default();
        world.set(I64Vec3::Y, Block::WATER);
        for (shape, bed) in [
            (Shape::Inner, 0.625),
            (Shape::Outer, 0.25),
            (Shape::LowInner, 0.3125),
            (Shape::HighOuter, 0.625),
        ] {
            world.set(I64Vec3::ZERO, Block::SAND.with_shape(shape).unwrap());
            let at = |y| vec3(0.625, y, 0.75);
            assert!(!in_water(&world, at(bed - EPS).into()));
            assert!(in_water(&world, at(bed).into()));
            assert!(in_water(&world, at(1.0 - EPS).into()));
            assert_eq!(Player::new(at(0.)).immersion(&world), 1.8 - bed);
        }
    }

    #[test]
    fn scoop_sees_through_flow_but_respects_slope_and_reach() {
        let mut world = World::default();
        let flow = Block::new(Block::WATER.id(), 8, 0).unwrap();
        world.set(I64Vec3::ZERO, flow);
        let spring = I64Vec3::X * 2;
        world.set(spring, Block::SPRING);
        let eye = vec3(0.5, flow.water_height() * 0.5, 0.5);
        assert!(in_water(&world, eye.into()));
        assert!(!in_water(&world, eye.with_y(flow.water_height()).into()));
        assert!(raycast_water(&world, eye, Vec3::X, 1.49).is_none());
        let hit = raycast_water(&world, eye, Vec3::X, 1.5).unwrap();
        assert_eq!(hit.block, spring);
        assert_eq!(hit.normal, I64Vec3::NEG_X);
        world.set(I64Vec3::X, Block::STONE.with_shape(Shape::Ramp).unwrap());
        assert!(raycast_water(&world, eye, Vec3::X, 7.).is_none());
        let clear = vec3(0.5, 0.75, 0.5);
        assert_eq!(
            raycast_water(&world, clear, Vec3::X, 7.).unwrap().block,
            spring
        );
        assert!(raycast_water(&world, clear.with_y(0.9), Vec3::X, 7.).is_none());
    }

    #[test]
    fn falling_into_deep_water_then_diving_and_resurfacing() {
        let mut world = World::default();
        let base = I64Vec3::new(1 << 60, -4, -(1 << 60));
        world.set(base - I64Vec3::Y, Block::SAND);
        for i in 0..5 {
            world.set(base + I64Vec3::Y * i, Block::WATER);
        }
        let mut player = Player::new(Position::new(base, vec3(0.5, 9., 0.5)));
        player.step(&world, Vec3::ZERO, false, false, 4.);
        let floating = player.feet.relative_to(base).y;
        assert!((floating - 3.575).abs() < 0.001);
        assert!(!player.grounded && !in_water(&world, player.eye()));
        player.swim_step(&world, Vec3::ZERO, false, true, false, 2.);
        assert!(in_water(&world, player.eye()));
        assert!(player.grounded);
        assert_eq!(player.feet.relative_to(base).y, 0.);
        player.step(&world, Vec3::ZERO, true, false, 2.);
        assert!(!in_water(&world, player.eye()));
        assert!(player.feet.relative_to(base).y > floating);
        // Holding jump in open water stays buoyant without repeated leaps.
        assert!(in_water(&world, player.feet));
        player.step(&world, Vec3::ZERO, false, false, 3.);
        assert!((player.feet.relative_to(base).y - floating).abs() < 0.001);
    }

    #[test]
    fn shallows_slow_walking_and_deeper_water_requires_swimming() {
        let mut world = World::default();
        for x in 0..=6 {
            for z in 0..3 {
                world.set(I64Vec3::new(x, -1, z), Block::SAND);
                for y in 0..z {
                    world.set(I64Vec3::new(x, y, z), Block::WATER);
                }
            }
        }
        let walk = |z: f32| {
            let mut player = Player::new(vec3(0.5, 0., z + 0.5));
            player.step(&world, Vec3::ZERO, false, false, 2.);
            player.step(&world, Vec3::X, false, false, 1.);
            let p = player.feet.relative_to(I64Vec3::ZERO);
            assert_eq!(player.grounded, z < 2.);
            p.x - 0.5
        };
        let [dry, wade, swim] = [0., 1., 2.].map(walk);
        assert!((dry - 4.5).abs() < EPS);
        assert!(dry > wade && wade > swim && swim > 2.);
    }

    #[test]
    fn a_stroke_can_clear_a_low_bank_but_cannot_pass_through_an_overhang() {
        let mut world = World::default();
        for x in -2..=0 {
            for y in -2..=0 {
                world.set(I64Vec3::new(x, y, 0), Block::WATER);
            }
        }
        for x in 1..=5 {
            for y in -2..=1 {
                world.set(I64Vec3::new(x, y, 0), Block::STONE);
            }
        }
        let ceiling = I64Vec3::Y * 3;
        let start = vec3(-0.5, -0.425, 0.5);
        let mut player = Player::new(start);
        player.step(&world, Vec3::X, true, false, 1.25);
        assert!(player.grounded && player.feet.block.x >= 1);
        assert_eq!(player.feet.block.y, 2);
        world.set(ceiling, Block::BRICK);
        let mut player = Player::new(start);
        player.step(&world, Vec3::X, true, false, 1.25);
        assert!(player.feet.block.x < 1);
        assert!(!player.overlaps(ceiling));
    }

    #[test]
    fn swimmers_can_leave_both_sides_of_the_spawn_river() {
        let mut world = World::seeded(42);
        for x in [-1, 0] {
            for z in [-1, 0] {
                world.load_column(glam::i64vec2(x, z));
            }
        }
        for (x, z, direction) in [
            (-2.5, 3.5, Vec3::NEG_Z),
            (-1.5, 3.5, Vec3::NEG_Z),
            (2.5, 5.5, Vec3::Z),
            (3.5, 5.5, Vec3::Z),
        ] {
            for fps in [10, 60, 120] {
                let mut player = Player::new(vec3(x, 6., z));
                player.step(&world, Vec3::ZERO, false, false, 3.);
                assert!(in_water(&world, player.feet));
                assert!(!in_water(&world, player.eye()));
                for _ in 0..fps * 3 / 2 {
                    let rise = in_water(&world, player.feet);
                    player.swim_step(&world, direction, rise, false, false, 1. / fps as f32);
                }
                assert!(
                    player.grounded && player.feet.block.y == 6,
                    "{fps} fps: {:?}",
                    player.feet
                );
            }
        }
    }

    // At the center of the cell the player spans the inner 60% of each
    // axis. Check both edges and all potentially covered profile peaks.
    fn center_support(block: Block) -> f32 {
        let samples = [0.2, 0.25, 0.375, 0.5, 0.625, 0.75, 0.8];
        samples
            .into_iter()
            .flat_map(|x| samples.map(|z| block.thickness(x, z)))
            .fold(0., f32::max)
    }

    #[test]
    fn landing_on_slopes_matches_the_first_physics_step() {
        let mut world = World::default();
        let ground = I64Vec3::new(1 << 60, -16, -(1 << 60));
        for shape in Shape::ALL {
            for facing in [0, 4, 8, 12] {
                let surface = Block::shaped(Block::SNOW.id(), 0, facing, shape).unwrap();
                world.set(ground, surface);
                let mut player = Player::standing_on(&world, ground);
                let start = player.feet.relative_to(ground);
                assert!(player.grounded && !player.overlaps_block(ground, surface));
                assert!((start.y - center_support(surface)).abs() < EPS, "{shape:?}");
                player.step(&world, Vec3::ZERO, false, false, 1. / 60.);
                assert!(player.grounded);
                assert!(player.feet.relative_to(ground).abs_diff_eq(start, EPS));
            }
        }
    }

    #[test]
    fn both_respawn_paths_settle_on_edited_slopes() {
        let mut world = World::default();
        let ramp = Block::SAND.with_shape(Shape::LowRamp).unwrap();
        world.set(I64Vec3::new(0, 5, 10), ramp);
        assert!(
            world
                .safe_spawn(false)
                .abs_diff_eq(vec3(0.5, 5.4, 10.5), EPS)
        );
        // A roof makes the original spawn unsafe. The fallback selects its top.
        world.set(I64Vec3::new(0, 7, 10), ramp);
        assert!(
            world
                .safe_spawn(false)
                .abs_diff_eq(vec3(0.5, 7.4, 10.5), EPS)
        );
    }

    #[test]
    fn ascends_and_descends_all_grades_across_remote_seams_in_every_direction() {
        use Shape::*;
        check_grade(&[(Ramp, 0, 0), (Ramp, 1, 1)], 2, 2);
        check_grade(&[(LowRamp, 0, 0), (HighRamp, 1, 0)], 2, 1);
        check_grade(&[(SteepLowRamp, 0, 0), (SteepHighRamp, 0, 1)], 1, 2);
        check_grade(
            &[
                (QuarterRamp1, 0, 0),
                (QuarterRamp2, 1, 0),
                (QuarterRamp3, 2, 0),
                (QuarterRamp4, 3, 0),
            ],
            4,
            1,
        );
    }

    #[test]
    fn quarter_steps_connect_flat_and_sloping_terraces_in_both_directions() {
        use Shape::*;
        let origin = I64Vec3::new(1 << 60, 15, -(1 << 60));
        let mut world = World::default();
        for x in -1..=3 {
            world.set(origin + I64Vec3::X * x - I64Vec3::Y, Block::STONE);
        }
        for row in [
            [QuarterSlab, HalfSlab, ThreeQuarterSlab, Cube],
            // A quarter step at each end of a ramp. The horizontal
            // movement along the incline adds to the drop on descent.
            [QuarterRamp2, ThreeQuarterSlab, QuarterRamp4, Cube],
        ] {
            for (x, shape) in row.into_iter().enumerate() {
                world.set(
                    origin + I64Vec3::X * x as i64,
                    Block::shaped(Block::SNOW.id(), 0, 4, shape).unwrap(),
                );
            }
            let mut player = Player::standing_on(&world, origin - I64Vec3::X - I64Vec3::Y);
            for (dir, expected) in [
                (Vec3::X, vec3(3.5, 1., 0.5)),
                (Vec3::NEG_X, vec3(-0.5, 0., 0.5)),
            ] {
                for _ in 0..32 {
                    player.step(&world, dir, false, true, 1. / 60.);
                    assert!(player.grounded, "{row:?} {:?}", player.feet);
                }
                assert!(player.feet.relative_to(origin).abs_diff_eq(expected, EPS));
            }
        }
    }

    #[test]
    fn stepping_requires_headroom_and_ground_and_does_not_scale_taller_ledges() {
        let mut world = World::default();
        let floor = I64Vec3::NEG_X - I64Vec3::Y;
        world.set(floor, Block::STONE);
        world.set(
            I64Vec3::ZERO,
            Block::STONE.with_shape(Shape::QuarterSlab).unwrap(),
        );
        world.set(I64Vec3::Y * 2, Block::STONE);
        let mut player = Player::standing_on(&world, floor);
        player.step(&world, Vec3::X, false, false, 0.25);
        let stopped = vec3(-MAX.x, 0., 0.5);
        let feet = |p: &Player| p.feet.relative_to(I64Vec3::ZERO);
        assert!(feet(&player).abs_diff_eq(stopped, EPS));
        world.set(I64Vec3::Y * 2, Block::AIR);
        player.step(&world, Vec3::X, true, false, 1. / 60.);
        let jump = feet(&player);
        assert!(!player.grounded && jump.y > 0. && jump.y < STEP_HEIGHT);
        assert!((jump.x - stopped.x).abs() < EPS);
        let mut falling = Player::new(stopped.with_y(0.35));
        falling.step(&world, Vec3::X, false, false, 1. / 60.);
        assert!(!falling.grounded && feet(&falling).y > STEP_HEIGHT);

        world.set(
            I64Vec3::ZERO,
            Block::STONE.with_shape(Shape::HalfSlab).unwrap(),
        );
        let mut player = Player::standing_on(&world, floor);
        player.step(&world, Vec3::X, false, false, 0.25);
        assert!(feet(&player).abs_diff_eq(stopped, EPS));
        let mut player = Player::standing_on(&world, I64Vec3::ZERO);
        player.step(&world, Vec3::NEG_X, false, true, 7. / 60.);
        assert!(!player.grounded && player.feet.offset.y > 0.45);
    }

    fn check_grade(parts: &[(Shape, i64, i64)], run: i64, rise: i64) {
        for (facing, uphill) in [I64Vec3::NEG_Z, I64Vec3::X, I64Vec3::Z, I64Vec3::NEG_X]
            .into_iter()
            .enumerate()
        {
            let origin = I64Vec3::new(1 << 60, -16, -(1 << 60)) - uphill;
            let grass = Block::new(Block::GRASS.id(), 0, 4 * facing as u8).unwrap();
            let mut world = World::default();
            world.set(origin - uphill - I64Vec3::Y, Block::STONE);
            for &(shape, x, y) in parts {
                let cell = origin + uphill * x + I64Vec3::Y * y;
                let below = cell - I64Vec3::Y;
                if world.get(below).is_air() {
                    world.set(below, Block::STONE);
                }
                world.set(cell, grass.with_shape(shape).unwrap());
            }
            world.set(
                origin + uphill * run + I64Vec3::Y * (rise - 1),
                Block::STONE,
            );
            let start = vec3(0.5, 0., 0.5) - uphill.as_vec3();
            let mut player = Player::new(Position::new(origin, start));
            for sign in [1., -1.] {
                let steps = 8 * (run + 1);
                for i in 1..=steps {
                    player.step(&world, sign * uphill.as_vec3(), false, true, 1. / 60.);
                    let travel = if sign > 0. { i } else { steps - i } as f32 * 0.125;
                    let height = (travel - 0.2).clamp(0., run as f32) * rise as f32 / run as f32;
                    let expected = start + travel * uphill.as_vec3() + height * Vec3::Y;
                    let feet = player.feet.relative_to(origin);
                    assert!(feet.abs_diff_eq(expected, 1e-5), "{feet:?} vs {expected:?}");
                    assert!(player.grounded);
                }
            }
        }
    }

    #[test]
    fn traverses_both_corner_creases_and_can_jump_on_them() {
        for shape in Shape::ALL {
            if !matches!(shape.profile(), Shape::Inner | Shape::Outer) {
                continue;
            }
            let mut world = World::default();
            let corner = Block::GRASS.with_shape(shape).unwrap();
            world.set(I64Vec3::ZERO, corner);
            let mut player = Player::new(vec3(0.35, 3., 0.5));
            player.step(&world, Vec3::ZERO, false, false, 1.);
            assert!(player.grounded);
            for _ in 0..4 {
                player.step(&world, Vec3::X, false, false, 1. / 60.);
                let feet = player.feet.relative_to(I64Vec3::ZERO);
                assert!(player.grounded);
                assert!((feet.y - corner.surface_height(feet.x + 0.3, 0.2)).abs() < EPS);
                assert!(!player.overlaps_block(I64Vec3::ZERO, corner));
                assert_eq!(
                    player.overlaps_block(I64Vec3::ZERO, Block::STONE),
                    feet.y < 1. - EPS
                );
            }
            let ground = player.feet.relative_to(I64Vec3::ZERO);
            assert!((ground.x - 0.65).abs() < EPS);
            player.step(&world, Vec3::ZERO, true, false, 0.2);
            assert!(!player.grounded && player.feet.relative_to(I64Vec3::ZERO).y > ground.y + 1.);
            player.step(&world, Vec3::ZERO, false, false, 1.);
            assert!(player.grounded);
            assert!(
                player
                    .feet
                    .relative_to(I64Vec3::ZERO)
                    .abs_diff_eq(ground, EPS)
            );
        }
    }

    #[test]
    fn inverted_pieces_have_sloping_ceilings_and_flat_tops() {
        let cell = I64Vec3::new(1 << 60, 2, -(1 << 60));
        for shape in Shape::ALL.into_iter().filter(|s| s.can_flip()) {
            for orientation in [2, 6, 10, 14] {
                let piece = Block::new(Block::AMBER.id(), 0, orientation)
                    .unwrap()
                    .with_shape(shape)
                    .unwrap();
                let mut world = World::default();
                world.set(cell, piece);
                let under = vec3(0.5, -2., 0.5);
                let mut player = Player::new(Position::new(cell, under));
                let bottom = 1. - center_support(piece);
                assert!(player.move_vertical(&world, 1.));
                let head = player.feet.relative_to(cell).y + MAX.y;
                assert!((head - bottom).abs() < EPS);
                assert!(!player.overlaps_block(cell, piece));
                assert_eq!(player.overlaps_block(cell, Block::STONE), bottom > EPS);
                player.feet = Position::new(cell, under.with_y(bottom - MAX.y + 0.01));
                assert!(player.overlaps_block(cell, piece));

                player.feet = Position::new(cell, under.with_y(1.2));
                assert!(player.move_vertical(&world, -0.5));
                assert_eq!(player.feet.relative_to(cell).y, 1.);
            }
        }
    }

    #[test]
    fn players_and_smaller_creatures_follow_a_round_cap_in_both_directions() {
        for shape in [Shape::Dome, Shape::Barrel] {
            let mut world = World::default();
            let piece = Block::shaped(Block::STONE.id(), 0, 4, shape).unwrap();
            world.set(I64Vec3::ZERO, piece);
            for x in -1..=1 {
                world.set(I64Vec3::new(x, -1, 0), Block::STONE);
            }
            for radius in [0.18, MAX.x] {
                let mut player = Player::with_dimensions(vec3(-0.5, 0., 0.5).into(), radius, 1.5);
                for dir in [Vec3::X, Vec3::NEG_X] {
                    for _ in 0..16 {
                        player.step(&world, dir, false, true, 1. / 60.);
                        let feet = player.feet.relative_to(I64Vec3::ZERO);
                        let peak = 0.5_f32.clamp(feet.x - radius, feet.x + radius);
                        let height = piece.thickness(peak.clamp(0., 1.), 0.5);
                        assert!(
                            player.grounded && (feet.y - height).abs() < EPS,
                            "{shape:?} {feet} {height}"
                        );
                        assert!(!player.overlaps_block(I64Vec3::ZERO, piece));
                    }
                    assert!((player.feet.relative_to(I64Vec3::ZERO).x - 0.5 - dir.x).abs() < EPS);
                }
            }
        }
    }

    #[test]
    fn near_grid_contact_does_not_block_or_drop_a_player_on_a_round_edge() {
        let mut world = World::default();
        world.set(
            I64Vec3::ZERO,
            Block::shaped(Block::STONE.id(), 0, 4, Shape::Barrel).unwrap(),
        );
        for x in -1..=1 {
            world.set(I64Vec3::new(x, -1, 0), Block::STONE);
        }
        // The toe is just within the footprint tolerance. A nearly vertical
        // curve can rise farther than that same tolerance in Y.
        let start = vec3(-MAX.x + EPS * 0.5, 0., 0.5);
        let mut player = Player::new(start);
        for dir in [Vec3::X, Vec3::NEG_X] {
            for _ in 0..16 {
                player.step(&world, dir, false, true, 1. / 75.);
                assert!(player.grounded);
            }
            let expected = if dir.x > 0. { start + 1.6 * dir } else { start };
            assert!(
                player
                    .feet
                    .relative_to(I64Vec3::ZERO)
                    .abs_diff_eq(expected, EPS)
            );
        }
    }

    #[test]
    fn steep_upper_piece_can_be_passed_through_on_its_empty_side() {
        for orientation in [4, 6] {
            let piece =
                Block::shaped(Block::WOOD.id(), 0, orientation, Shape::SteepHighRamp).unwrap();
            let mut world = World::default();
            world.set(I64Vec3::ZERO, piece);
            let mut player = Player::new(vec3(0.1, 1.2, 0.5));
            assert!(!player.move_vertical(&world, -2.));
            assert!(!player.overlaps_block(I64Vec3::ZERO, piece));
            assert!(!player.move_vertical(&world, 2.));
            let origin = vec3(0.1, 2., 0.5);
            assert!(raycast_solid(&world, origin, Vec3::NEG_Y, 3.).is_none());
            world.set(I64Vec3::NEG_Y, Block::STONE);
            let hit = raycast(&world, origin, Vec3::NEG_Y, 3.).unwrap();
            assert_eq!(hit.block, I64Vec3::NEG_Y);
        }
    }

    #[test]
    fn a_grazing_ray_intercepts_a_curved_cap_between_clear_ends() {
        for orientation in [0, 2] {
            let mut world = World::default();
            let cap = Block::shaped(Block::BRICK.id(), 0, orientation, Shape::Dome).unwrap();
            world.set(I64Vec3::ZERO, cap);
            let y = if cap.inverted() { 0.005 } else { 0.995 };
            let eye = vec3(0.5, y, 0.07);
            assert!(raycast_solid(&world, eye, Vec3::Z, 0.40).is_none());
            let hit = raycast_solid(&world, eye, Vec3::Z, 0.81).unwrap();
            assert_eq!(
                hit.normal,
                if cap.inverted() {
                    I64Vec3::NEG_Y
                } else {
                    I64Vec3::Y
                }
            );
        }
    }

    #[test]
    fn walks_under_shallow_overhang_until_the_leading_edge_touches() {
        let mut world = World::default();
        let piece = Block::from_shallow(Block::AMBER, [1, 1, 0, 0], true).unwrap();
        world.set(I64Vec3::Y, piece);
        for z in 0..=2 {
            world.set(I64Vec3::new(0, -1, z), Block::STONE);
        }
        let mut player = Player::new(vec3(0.5, 0., 1.5));
        player.step(&world, Vec3::NEG_Z, false, false, 0.5);
        // Front at Z=0.6, where the underside reaches head height (Y=1.8).
        assert!(player.feet.offset.abs_diff_eq(vec3(0.5, 0., 0.9), EPS));
        assert!(player.grounded && !player.overlaps_block(I64Vec3::Y, piece));
        player.step(&world, Vec3::Z, false, false, 0.25);
        assert!(player.feet.relative_to(I64Vec3::ZERO).z > 2.);
    }

    #[test]
    fn head_cannot_skip_a_thin_inverted_tip_when_crossing_a_grid_plane() {
        let mut world = World::default();
        let piece = Block::from_shallow(Block::AMBER, [1, 1, 0, 0], true).unwrap();
        world.set(I64Vec3::Y, piece);
        let mut player = Player::new(vec3(0.5, 0.14, 1.25));
        assert!(player.move_vertical(&world, 0.13));
        assert!((player.feet.offset.y + MAX.y - 1.975).abs() < EPS);
    }

    #[test]
    fn terminal_speed_cannot_skip_a_thin_wedge() {
        let mut world = World::default();
        world.set(I64Vec3::ZERO, Block::GRASS.with_shape(Shape::Ramp).unwrap());
        let mut player = Player::new(vec3(0.5, 0.45, 1.25));
        player.vertical_speed = -42.;
        player.step(&world, Vec3::ZERO, false, false, 1. / 60.);
        assert!(player.grounded);
        assert!((player.feet.offset.y - 0.05).abs() < EPS);
    }

    #[test]
    fn ramps_respect_low_ceilings_and_the_high_side_is_a_wall() {
        let mut world = World::default();
        let ramp = Block::GRASS.with_shape(Shape::Ramp).unwrap();
        world.set(I64Vec3::ZERO, ramp);
        world.set(I64Vec3::Y * 2, Block::STONE);
        for z in -1..=1 {
            world.set(I64Vec3::new(0, -1, z), Block::STONE);
        }
        let mut low = Player::new(vec3(0.5, 0., 1.5));
        low.step(&world, Vec3::NEG_Z, false, true, 0.5);
        assert!(low.grounded && low.feet.offset.y > 0.);
        assert!(!low.overlaps(I64Vec3::Y * 2));
        assert!(!low.overlaps_block(I64Vec3::ZERO, ramp));
        let mut high = Player::new(vec3(0.5, 0., -0.5));
        high.step(&world, Vec3::Z, false, true, 0.5);
        assert!(high.grounded);
        assert!(
            high.feet
                .relative_to(I64Vec3::ZERO)
                .abs_diff_eq(vec3(0.5, 0., -0.3), EPS)
        );
    }

    #[test]
    fn rays_pass_through_empty_space_and_target_the_actual_ramp_surface() {
        let origin = I64Vec3::new(-(1 << 60), 100, 1 << 60);
        let mut world = World::default();
        world.set(origin, Block::GRASS.with_shape(Shape::Ramp).unwrap());
        world.set(origin + I64Vec3::X, Block::STONE);
        let shot = |p, d, reach| raycast(&world, Position::new(origin, p), d, reach);
        let far = shot(vec3(-0.5, 0.5, 0.75), Vec3::X, 2.).unwrap();
        assert_eq!(far.block, origin + I64Vec3::X);
        assert_eq!(far.normal, I64Vec3::NEG_X);
        let side = shot(vec3(-0.5, 0.5, 0.25), Vec3::X, 2.).unwrap();
        assert_eq!(side.block, origin);
        assert_eq!(side.normal, I64Vec3::NEG_X);
        let eye = vec3(0.5, 0.5, 0.75);
        assert!(shot(eye, Vec3::NEG_Z, 0.24).is_none());
        assert_eq!(shot(eye, Vec3::NEG_Z, 0.25).unwrap().normal, I64Vec3::Y);
        assert_eq!(shot(eye, Vec3::NEG_Y, 0.25).unwrap().normal, I64Vec3::Y);
        assert_eq!(
            shot(vec3(0.5, -1., 0.5), Vec3::Y, 2.).unwrap().normal,
            I64Vec3::NEG_Y
        );
    }

    #[test]
    fn a_ray_can_hit_a_corner_ridge_between_two_clear_endpoints() {
        for (orientation, x, dx) in [(0, 0.1, 1.), (4, 0.9, -1.)] {
            let mut world = World::default();
            let corner = Block::new(Block::GRASS.id(), 0, orientation)
                .unwrap()
                .with_shape(Shape::Outer)
                .unwrap();
            world.set(I64Vec3::ZERO, corner);
            let shot = |y| raycast(&world, vec3(x, y, 0.1), vec3(dx, 0., 1.), 2.);
            assert!(shot(0.6).is_none());
            assert_eq!(shot(0.4).unwrap().normal, I64Vec3::Y);
        }
    }

    #[test]
    fn rays_measure_actual_clearance_above_and_below_reversible_pieces() {
        for shape in Shape::ALL.into_iter().filter(|s| s.can_flip()) {
            for orientation in [0, 2, 4, 6, 8, 10, 12, 14] {
                let mut world = World::default();
                let piece = Block::new(Block::AMBER.id(), 0, orientation)
                    .unwrap()
                    .with_shape(shape)
                    .unwrap();
                world.set(I64Vec3::ZERO, piece);
                let (y, direction) = if piece.inverted() {
                    (-1., Vec3::Y)
                } else {
                    (2., Vec3::NEG_Y)
                };
                for (x, z) in [(0.25, 0.5), (0.06, 0.71), (0.85, 0.13), (0.54, 0.76)] {
                    let eye = vec3(x, y, z);
                    let h = piece.thickness(x, z);
                    if h == 0. {
                        assert!(raycast(&world, eye, direction, 3.).is_none());
                        continue;
                    }
                    let distance = 2. - h;
                    assert!(raycast(&world, eye, direction, distance - 0.01).is_none());
                    let hit = raycast(&world, eye, direction, distance).unwrap();
                    assert_eq!(hit.block, I64Vec3::ZERO);
                    assert_eq!(hit.normal, -direction.as_i64vec3());
                }
            }
        }
    }

    #[test]
    fn ray_can_pass_under_a_fold_or_hit_its_lowest_point() {
        let mut world = World::default();
        let piece = Block::from_shallow(Block::AMBER, [0, 1, 0, 0], true).unwrap();
        world.set(I64Vec3::ZERO, piece);
        world.set(I64Vec3::X + I64Vec3::Z, Block::STONE);
        let shot = |y| raycast(&world, vec3(0.1, y, 0.1), vec3(1., 0., 1.), 2.).unwrap();
        assert_eq!(shot(0.7).block, I64Vec3::X + I64Vec3::Z);
        let hit = shot(0.8);
        assert_eq!(hit.block, I64Vec3::ZERO);
        assert_eq!(hit.normal, I64Vec3::NEG_Y);
    }

    #[test]
    fn falls_onto_a_single_block_then_jumps_and_lands() {
        let mut world = World::default();
        world.set(I64Vec3::ZERO, Block::STONE);
        let mut player = Player::new(Vec3::new(0.5, 9.0, 0.5));
        player.step(&world, Vec3::ZERO, false, false, 1.0);
        assert!(player.grounded);
        assert_eq!(player.feet.relative_to(I64Vec3::ZERO).y, 1.0);
        assert!(!player.overlaps(I64Vec3::ZERO));
        assert!(player.overlaps(I64Vec3::Y));

        player.step(&world, Vec3::ZERO, true, false, 0.3);
        assert!(player.feet.relative_to(I64Vec3::ZERO).y > 2.0 && !player.grounded);
        player.step(&world, Vec3::ZERO, true, false, 0.5);
        assert!(player.grounded, "cannot jump in midair");
    }

    #[test]
    fn ceiling_stops_ascent_without_grounding() {
        let mut world = World::default();
        world.set(I64Vec3::ZERO, Block::STONE);
        world.set(I64Vec3::Y * 3, Block::STONE);
        let mut player = Player::new(Vec3::new(0.5, 1.0, 0.5));
        player.step(&world, Vec3::ZERO, false, false, 0.1);
        player.step(&world, Vec3::ZERO, true, false, 0.05);
        assert!(!player.grounded);
        assert!(
            player.feet.relative_to(I64Vec3::ZERO).y > 1.0
                && player.feet.relative_to(I64Vec3::ZERO).y <= 1.2
        );
    }

    #[test]
    fn sprints_along_a_wall_across_floor_seams() {
        let mut world = World::default();
        for z in 0..5 {
            world.set(I64Vec3::new(0, 0, z), Block::STONE);
            world.set(I64Vec3::new(-1, 1, z), Block::STONE);
        }
        let mut player = Player::new(Vec3::new(0.5, 1.0, 0.5));
        player.step(&world, Vec3::new(-1.0, 0.0, 1.0), false, true, 0.5);
        assert!(player.grounded && player.feet.relative_to(I64Vec3::ZERO).z > 3.0);
        assert_eq!(player.feet.relative_to(I64Vec3::ZERO).x, 0.3);
        assert!(!player.overlaps(I64Vec3::new(-1, 1, 3)));
    }

    #[test]
    fn ray_selects_nearest_face_within_reach_on_a_grid_line() {
        let mut world = World::default();
        let block = I64Vec3::new(0, 1, -3);
        world.set(block, Block::STONE);
        world.set(block - I64Vec3::Z, Block::STONE);
        let eye = Vec3::Y;
        assert!(raycast(&world, eye, Vec3::NEG_Z, 1.99).is_none());
        let hit = raycast(&world, eye, Vec3::NEG_Z * 5.0, 2.0).unwrap();
        assert_eq!(hit.block, block);
        assert_eq!(hit.normal, I64Vec3::Z);
        assert!(raycast(&world, eye, Vec3::ZERO, 10.0).is_none());
    }

    #[test]
    fn oblique_ray_gives_the_adjacent_placement_cell() {
        let mut world = World::default();
        world.set(I64Vec3::new(1, 2, 0), Block::STONE);
        let hit = raycast(&world, Vec3::splat(0.5), Vec3::new(1.0, 2.0, 0.0), 2.0).unwrap();
        assert_eq!(hit.block + hit.normal, I64Vec3::new(1, 1, 0));
    }

    #[test]
    fn movement_and_targeting_are_invariant_beyond_double_precision() {
        for origin in [
            I64Vec3::ZERO,
            I64Vec3::new(1 << 60, MIN_Y, -(1 << 60)),
            I64Vec3::new(-HORIZONTAL_LIMIT + 10, MAX_Y, HORIZONTAL_LIMIT - 10),
        ] {
            let mut world = World::default();
            for x in -2..=3 {
                world.set(origin + I64Vec3::X * x, Block::STONE);
            }
            let start = Position {
                block: origin + I64Vec3::Y,
                offset: Vec3::new(0.75, 0., 0.5),
            };
            let mut player = Player::new(start);
            player.step(&world, Vec3::X, false, false, 0.25);
            assert!(player.grounded && player.feet.is_valid());
            assert!(
                player
                    .feet
                    .relative_to(origin)
                    .abs_diff_eq(Vec3::new(1.875, 1., 0.5), 1e-5)
            );
            let hit = raycast(&world, player.eye(), Vec3::NEG_Y, 2.).unwrap();
            assert_eq!(hit.block, origin + I64Vec3::X);
            assert_eq!(hit.normal, I64Vec3::Y);
            assert!(player.overlaps(hit.block + hit.normal));
            player.step(&world, Vec3::NEG_X, false, false, 0.5);
            assert_eq!(player.feet.block, origin + I64Vec3::new(-1, 1, 0));
            assert!(
                player
                    .feet
                    .relative_to(origin)
                    .abs_diff_eq(Vec3::new(-0.375, 1., 0.5), 1e-5)
            );
        }
    }

    #[test]
    fn invalid_positions_and_extreme_separation_are_handled() {
        let mut a = Position {
            block: I64Vec3::X * HORIZONTAL_LIMIT,
            offset: Vec3::splat(0.5),
        };
        let b = -a.block;
        assert!(a.is_valid());
        assert!(!Player::new(a).overlaps(b));
        assert!(a.relative_to(b).x > 1e18);
        a.offset.x = 1.;
        assert!(!a.is_valid());
        a.offset.x = f32::NAN;
        assert!(!a.is_valid());
        a.offset = Vec3::ZERO;
        a.block.x = i64::MIN;
        assert!(!a.is_valid());
    }
}
