//! One turn takes 20 minutes. Phase zero is 06:00, with the sun due east.
use glam::{Vec3, vec3};
use voxel42_world::player::Position;

/// The cloud field repeats every 1,024 blocks. Wrap before floating-point
/// conversion so a single step still moves the clouds at the world limits.
fn air_origin(eye: Position) -> Vec3 {
    vec3(
        eye.block.x.rem_euclid(1024) as f32 + eye.offset.x,
        eye.block.z.rem_euclid(1024) as f32 + eye.offset.z,
        eye.block.y as f32 + eye.offset.y,
    )
}

const PERIOD: f64 = 1200.;
const START: f64 = 35.;

fn cloud_turn(phase: f64) -> f32 {
    ((phase - START) / PERIOD) as f32
}

pub struct Clock {
    local: f64,
    preview: Option<Sky>,
    // The sample is paired with a monotonic browser timestamp. A suspended
    // tab or a slow frame cannot slow the clock relative to other explorers.
    server: Option<(f64, f64)>,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            local: START,
            preview: None,
            server: None,
        }
    }
}

impl Clock {
    pub fn sync(&mut self, phase: f64, now_ms: f64) {
        if (0.0..PERIOD).contains(&phase) {
            self.preview = None;
            self.server = Some((phase, now_ms));
        }
    }

    pub fn advance(&mut self, elapsed: f32) {
        if self.server.is_none() && elapsed.is_finite() && elapsed > 0. {
            self.local = (self.local + f64::from(elapsed)).rem_euclid(PERIOD);
        }
    }

    pub fn preview(&mut self, sky: Option<Sky>) {
        if self.server.is_none() {
            self.preview = sky;
        }
    }

    pub fn sky(&self, now_ms: f64) -> Sky {
        if let Some((phase, received)) = self.server {
            return Sky::at(phase + (now_ms - received) / 1000.);
        }
        // A lighting preview pins the sun but leaves the wind running.
        if let Some(sky) = self.preview {
            return Sky {
                cloud_turn: cloud_turn(self.local),
                ..sky
            };
        }
        Sky::at(self.local)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Sky {
    pub phase: f64,
    pub sun: Vec3,
    pub cloud_turn: f32,
}

impl Sky {
    /// Travel one whole cloud tile per day. Crosswind also returns to its
    /// starting point, keeping the wrap seamless for late joins and resyncs.
    pub fn air(self, eye: Position) -> Vec3 {
        let crosswind = (self.cloud_turn * std::f32::consts::TAU).sin() * 64.;
        air_origin(eye) - vec3(self.cloud_turn * 1024., crosswind, 0.)
    }

    pub fn at(seconds: f64) -> Self {
        let phase = seconds.rem_euclid(PERIOD);
        // Keep the shadow atlas reusable between eighth-second ticks.
        let angle = (phase * 8.).floor() * std::f64::consts::TAU / (PERIOD * 8.);
        let (height, east) = angle.sin_cos();
        let (up, south) = 63_f32.to_radians().sin_cos();
        let sun = vec3(east as f32, up * height as f32, south * height as f32);
        Self {
            phase,
            sun,
            cloud_turn: cloud_turn(phase),
        }
    }

    /// Keep a free-angle light for the north-facing material test and
    /// offline previews. The reported hour is the equivalent solar height.
    pub fn fixed(azimuth: f32, elevation: f32) -> Self {
        let (x, z) = azimuth.rem_euclid(360.).to_radians().sin_cos();
        let (y, horizontal) = elevation.clamp(3., 87.).to_radians().sin_cos();
        let morning = (y / 63_f32.to_radians().sin()).min(1.).asin();
        let seconds = f64::from(morning) * PERIOD / std::f64::consts::TAU;
        Self {
            phase: if x < 0. {
                PERIOD / 2. - seconds
            } else {
                seconds
            },
            sun: vec3(x * horizontal, y, -z * horizontal),
            cloud_turn: 0.,
        }
    }

    pub fn light(self) -> Vec3 {
        if self.sun.y < 0. { -self.sun } else { self.sun }
    }

    pub fn daylight(self) -> f32 {
        let t = ((self.sun.y + 0.16) / 0.30).clamp(0., 1.);
        t * t * (3. - 2. * t)
    }

    pub fn display(self) -> String {
        let minutes = (360 + (self.phase * 1.2) as u32) % 1440;
        format!("{:02}:{:02}", minutes / 60, minutes % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wind_survives_solar_previews_and_matches_late_joins_at_wrap() {
        let eye = Position::default();
        let mut clock = Clock::default();
        clock.preview(Some(Sky::at(900.)));
        let initial = clock.sky(0.);
        clock.advance(5.);
        assert_eq!(clock.sky(0.).phase, initial.phase);
        assert!(initial.air(eye).distance(clock.sky(0.).air(eye)) > 4.);
        clock.sync(1199.875, 1000.);
        let before = clock.sky(1000.).air(eye);
        let mut visitor = Clock::default();
        visitor.sync(0.125, 1250.);
        let after = visitor.sky(1250.).air(eye);
        assert_eq!(clock.sky(1250.).air(eye), after);
        assert!((after - before - Vec3::X * 1024.).length() < 0.25);
        assert_eq!(clock.sky(1520.).cloud_turn, visitor.sky(1520.).cloud_turn);
    }

    #[test]
    fn cloud_coordinates_are_local_at_both_world_limits() {
        let limit = voxel42_world::HORIZONTAL_LIMIT;
        for x in [limit - 2047, -limit + 2048, -1024, 0, 1024] {
            let p = Position::new(glam::i64vec3(x, 32767, -x), vec3(0.25, 0.5, 0.75));
            let origin = air_origin(p);
            let across = Position::new(p.block, p.offset + vec3(1., 0., -1.));
            let delta = air_origin(across) - origin;
            assert_eq!(delta.x.rem_euclid(1024.), 1.);
            assert_eq!(delta.y.rem_euclid(1024.), 1023.);
            assert_eq!(origin.z, 32767.5);
            assert_eq!(origin.x.fract(), 0.25);
            assert_eq!(origin.y.fract(), 0.75);
        }
    }

    #[test]
    fn orbit_and_shading_wrap_through_sunrise_and_midnight() {
        for (i, label) in ["06:00", "12:00", "18:00", "00:00", "06:00"]
            .iter()
            .enumerate()
        {
            assert_eq!(Sky::at(300. * i as f64).display(), *label);
        }
        assert_eq!(Sky::at(0.).sun, Vec3::X);
        assert!(Sky::at(600.).sun.abs_diff_eq(-Vec3::X, 0.001));
        assert_eq!(Sky::at(300.).daylight(), 1.);
        assert_eq!(Sky::at(900.).daylight(), 0.);
        assert_eq!(Sky::at(0.).sun, Sky::at(0.10).sun);
        assert!(
            Sky::at(300.)
                .light()
                .abs_diff_eq(Sky::at(900.).light(), 0.001)
        );
        for tick in 0..9600 {
            let time = f64::from(tick) * 0.125;
            let sky = Sky::at(time);
            let next = Sky::at(time + 0.125);
            assert!(sky.sun.is_normalized() && (0.0..0.90).contains(&sky.light().y));
            assert!(sky.sun.distance(next.sun) < 0.001);
            assert!((sky.daylight() - next.daylight()).abs() < 0.004);
        }
    }

    #[test]
    fn multiplayer_follows_elapsed_time_even_after_suspension_or_local_previews() {
        let mut clock = Clock::default();
        let fixed = Sky::fixed(4.94, 9.2);
        assert!(fixed.sun.abs_diff_eq(vec3(0.085, 0.16, -0.9835), 0.001));
        clock.preview(Some(fixed));
        clock.advance(10.);
        assert_eq!(clock.sky(0.).sun, fixed.sun);
        clock.preview(None);
        assert_eq!(clock.sky(0.).phase, 45.);
        clock.preview(Some(Sky::at(900.)));
        clock.sync(1199.75, 1000.);
        clock.advance(0.1);
        clock.preview(Some(fixed));
        assert_eq!(clock.sky(1750.).phase, 0.5);
        assert_eq!(clock.sky(1_501_750.).phase, 300.5);
        clock.sync(f64::NAN, 1_501_750.);
        assert_eq!(clock.sky(1_501_750.).phase, 300.5);
        clock.sync(301., 1_501_750.);
        assert_eq!(clock.sky(1_501_750.).phase, 301.);
    }
}
