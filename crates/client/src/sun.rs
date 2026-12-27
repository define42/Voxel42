//! One turn takes 20 minutes. Phase zero is 06:00, with the sun due east.
use glam::{I64Vec2, Vec3, vec3};
use voxel42_world::{
    player::Position,
    weather::{self, Weather},
};

/// The cloud field repeats every 1,024 blocks. Wrap before floating-point
/// conversion so a single step still moves the clouds at the world limits.
fn air_origin(eye: Position) -> Vec3 {
    vec3(
        eye.block.x.rem_euclid(1024) as f32 + eye.offset.x,
        eye.block.z.rem_euclid(1024) as f32 + eye.offset.z,
        eye.block.y as f32 + eye.offset.y,
    )
}

const PERIOD: f64 = weather::DAY_SECONDS as f64;
const START: f64 = 35.;

fn cloud_turn(phase: f64) -> f32 {
    ((phase - START) / PERIOD) as f32
}

pub struct Clock {
    local: f64,
    fixed_daylight: Option<Sky>,
    preview: Option<Sky>,
    weather_preview: Option<Weather>,
    // The sample is paired with a monotonic browser timestamp. A suspended
    // tab or a slow frame cannot slow the clock relative to other explorers.
    server: Option<(f64, f64)>,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            local: START,
            fixed_daylight: None,
            preview: None,
            weather_preview: None,
            server: None,
        }
    }
}

impl Clock {
    pub fn sync(&mut self, phase: f64, now_ms: f64) {
        if (0.0..PERIOD).contains(&phase) {
            self.preview = None;
            self.weather_preview = None;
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

    fn seconds(&self, now_ms: f64) -> f64 {
        if let Some((phase, received)) = self.server {
            phase + (now_ms - received) / 1000.
        } else {
            self.local
        }
    }

    // Time and weather previews are independent. Neither one changes the
    // running clock, and joining a room always clears both.
    pub fn preview_weather(&mut self, kind: &str) {
        if self.server.is_some() {
            return;
        }
        let clear = Weather::default();
        let cloudy = Weather { cloud: 1., ..clear };
        self.weather_preview = match kind {
            "clear" => Some(clear),
            "cloudy" => Some(cloudy),
            "rain" => Some(Weather { rain: 1., ..cloudy }),
            "snow" => Some(Weather { snow: 1., ..cloudy }),
            "fog" => Some(Weather {
                fog: 1.,
                cloud: 0.45,
                ..clear
            }),
            _ => None,
        };
    }

    pub fn weather(&self, seed: Option<u32>, pos: I64Vec2, now_ms: f64) -> Weather {
        self.weather_preview
            .unwrap_or_else(|| weather::sample(seed, pos, self.seconds(now_ms)))
    }

    pub fn set_fixed_daylight(&mut self, hour: u8) {
        self.fixed_daylight = (7..=17)
            .contains(&hour)
            .then(|| Sky::at((f64::from(hour) - 6.) * PERIOD / 24.));
    }

    pub fn sky(&self, now_ms: f64) -> Sky {
        if let Some(sky) = self.fixed_daylight {
            return Sky {
                cloud_turn: cloud_turn(self.seconds(now_ms).rem_euclid(PERIOD)),
                ..sky
            };
        }
        // A lighting preview pins the sun but leaves the wind running.
        if let Some(sky) = self.preview {
            return Sky {
                cloud_turn: cloud_turn(self.local),
                shadow_light: sky.light(),
                ..sky
            };
        }
        Sky::at(self.seconds(now_ms))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Sky {
    pub phase: f64,
    pub sun: Vec3,
    pub shadow_light: Vec3,
    pub cloud_turn: f32,
}

impl Sky {
    /// Travel one whole cloud tile per day. Crosswind also returns to its
    /// starting point, keeping the wrap seamless for late joins and resyncs.
    pub fn air(self, eye: Position) -> Vec3 {
        let crosswind = (self.cloud_turn * std::f32::consts::TAU).sin() * 64.;
        air_origin(eye) - vec3(self.cloud_turn * 1024., crosswind, 0.)
    }

    fn direction(tick: f64) -> Vec3 {
        let angle = tick * std::f64::consts::TAU / (PERIOD * 8.);
        let (height, east) = angle.sin_cos();
        let (up, south) = 63_f32.to_radians().sin_cos();
        vec3(east as f32, up * height as f32, south * height as f32)
    }

    pub fn at(seconds: f64) -> Self {
        let phase = seconds.rem_euclid(PERIOD);
        let tick = (phase * 8.).floor();
        let sun = Self::direction(tick);
        // Share shadow and air maps over two direct-light ticks. Never reuse
        // the setting sun's projection for the rising moon.
        let mut shadow = if tick % 2. == 0. {
            sun
        } else {
            Self::direction(tick - 1.)
        };
        if (shadow.y < 0.) != (sun.y < 0.) {
            shadow = sun;
        }
        Self {
            phase,
            sun,
            shadow_light: if shadow.y < 0. { -shadow } else { shadow },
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
        let sun = vec3(x * horizontal, y, -z * horizontal);
        Self {
            phase: if x < 0. {
                PERIOD / 2. - seconds
            } else {
                seconds
            },
            sun,
            shadow_light: sun,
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
    fn daylight_override_keeps_the_clock_and_wind_running() {
        let mut clock = Clock::default();
        clock.preview(Some(Sky::at(900.)));
        clock.set_fixed_daylight(7);
        assert_eq!(clock.sky(0.).display(), "07:00");
        clock.set_fixed_daylight(0);
        assert_eq!(clock.sky(0.).display(), "00:00");
        clock.set_fixed_daylight(12);
        clock.sync(900., 0.);
        assert_eq!(clock.sky(50000.).display(), "12:00");
        assert_ne!(clock.sky(0.).cloud_turn, clock.sky(50000.).cloud_turn);
        clock.set_fixed_daylight(0);
        assert_eq!(clock.sky(50000.).display(), "01:00");
    }

    #[test]
    fn weather_follows_the_room_through_late_joins_and_solo_previews() {
        let weather = |c: &Clock, now| c.weather(Some(42), I64Vec2::ZERO, now);
        let mut host = Clock::default();
        let mut guest = Clock::default();
        host.sync(280., 0.);
        guest.preview_weather("snow");
        assert_eq!(weather(&guest, 0.).label(), "Snow");
        guest.sync(300., 20000.);
        guest.preview_weather("clear");
        assert_eq!(weather(&guest, 20000.).label(), "Rain");
        for now in [20000., 63456., 1_342_300.] {
            assert_eq!(weather(&host, now), weather(&guest, now));
        }
        let mut solo = Clock::default();
        solo.preview_weather("fog");
        solo.preview(Some(Sky::at(900.)));
        solo.advance(265.);
        assert_eq!(weather(&solo, 0.).label(), "Fog");
        solo.preview_weather("auto");
        assert_eq!(weather(&solo, 0.), weather(&host, 20000.));
    }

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
    fn shadow_ticks_follow_the_active_light_and_preserve_previews() {
        let a = Sky::at(35.);
        let b = Sky::at(35.125);
        assert_ne!(a.light(), b.light());
        assert_eq!(a.shadow_light, b.shadow_light);
        assert_ne!(a.shadow_light, Sky::at(35.25).shadow_light);
        let fixed = Sky::fixed(47., 19.);
        assert_eq!(fixed.shadow_light, fixed.light());
        let mut clock = Clock::default();
        clock.preview(Some(b));
        assert_eq!(clock.sky(0.).shadow_light, b.light());
        for tick in 0..9600 {
            let sky = Sky::at(f64::from(tick) / 8.);
            assert!(sky.light().distance(sky.shadow_light) < 0.0007);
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
