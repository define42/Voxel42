//! Regional forecasts use the same seed and clock as the landscape and sun.
//! A late arrival can sample the current front without replaying any history.
use crate::{Biome, HORIZONTAL_LIMIT, climate, noise};
use glam::{I64Vec2, i64vec2, i64vec3};

pub const DAY_SECONDS: u32 = 20 * 60;
const REGION: i64 = 96;
// Independent noise channel chosen for a clear first sunrise on seed 42.
const WEATHER_CHANNEL: i64 = 814;

/// Additional cloud cover, precipitation and mist, each in 0..=1.
/// Adjacent warm and cold fronts can produce a mix of rain and snow.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Weather {
    pub cloud: f32,
    pub rain: f32,
    pub snow: f32,
    pub fog: f32,
}

impl Weather {
    pub fn label(self) -> &'static str {
        if self.rain + self.snow >= 0.1 {
            if self.snow > self.rain {
                "Snow"
            } else {
                "Rain"
            }
        } else if self.fog >= 0.35 {
            "Fog"
        } else if self.cloud >= 0.35 {
            "Cloudy"
        } else {
            "Clear"
        }
    }
}

fn smooth(x: f32, start: f32, end: f32) -> f32 {
    let t = ((x - start) / (end - start)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn forecast(seed: Option<u32>, region: I64Vec2, phase: f64) -> Weather {
    // Sample the original climate only at the region center. A single hill,
    // player edit or unloaded column cannot change the weather in the region.
    let (cold, moisture) = if let Some(seed) = seed {
        let c = climate(seed, region * REGION);
        let water = if c.biome == Biome::Desert {
            0.
        } else {
            0.4 + 0.6 * smooth(c.humidity as f32, 20., 55.)
        };
        (c.temperature < 25, water)
    } else {
        // The hand-built Ember Isles have no procedural climate.
        (false, 0.8)
    };

    // Stagger the fronts so they cross regional borders at different times.
    // Both ends of the local cycle are clear, including the clock wrap.
    let key = i64::from(seed.unwrap_or(0)) ^ WEATHER_CHANNEL;
    let roll = noise(i64vec3(region.x, key, region.y));
    let t = (phase + f64::from(roll % DAY_SECONDS)).rem_euclid(f64::from(DAY_SECONDS)) as f32;
    let bank = |start, peak, fade, end| smooth(t, start, peak) * (1. - smooth(t, fade, end));
    let cloud = bank(90., 190., 420., 490.);
    let shower = bank(215., 265., 350., 420.);
    let fog = bank(440., 500., 565., 660.) * moisture;
    // A second, shorter cloud bank brings showers to humid regions.
    let next = 690. + ((roll >> 16) % 120) as f32;
    let cloud = cloud + bank(next, next + 60., next + 170., next + 245.);
    let shower = shower * moisture
        + bank(next + 60., next + 105., next + 130., next + 170.) * smooth(moisture, 0.7, 1.);
    Weather {
        cloud,
        rain: if cold { 0. } else { shower },
        snow: if cold { shower } else { 0. },
        fog,
    }
}

// Each 96-block interval has a 48-block transition between neighboring
// forecasts. Inside a region's core only one forecast needs to be sampled.
fn blend(offset: i64, at: impl Fn(i64) -> Weather) -> Weather {
    let quarter = REGION as f32 / 4.;
    let t = smooth(offset as f32, quarter, 3. * quarter);
    if t == 0. {
        return at(0);
    }
    if t == 1. {
        return at(1);
    }
    let a = at(0);
    let b = at(1);
    let mix = |x, y| x + t * (y - x);
    Weather {
        cloud: mix(a.cloud, b.cloud),
        rain: mix(a.rain, b.rain),
        snow: mix(a.snow, b.snow),
        fog: mix(a.fog, b.fog),
    }
}

/// Sample at world block (X, Z) and elapsed seconds since sunrise.
pub fn sample(seed: Option<u32>, position: I64Vec2, phase_seconds: f64) -> Weather {
    if !phase_seconds.is_finite() {
        return Weather::default();
    }
    // Keep absolute coordinates integral even beyond the precision of f64.
    let limit = I64Vec2::splat(HORIZONTAL_LIMIT);
    let p = position.clamp(-limit, limit);
    let grid = p.div_euclid(I64Vec2::splat(REGION));
    let local = p - grid * REGION;
    blend(local.y, |z| {
        blend(local.x, |x| {
            forecast(seed, grid + i64vec2(x, z), phase_seconds)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spawn;
    use glam::Vec3Swizzles;

    fn difference(a: Weather, b: Weather) -> f32 {
        (a.cloud - b.cloud)
            .abs()
            .max((a.rain - b.rain).abs())
            .max((a.snow - b.snow).abs())
            .max((a.fog - b.fog).abs())
    }

    #[test]
    fn both_banks_share_the_forecast_even_after_a_late_join() {
        let bank = |side| spawn(side).xz().floor().as_i64vec2();
        let day = f64::from(DAY_SECONDS);
        for seed in [Some(42), Some(0), Some(u32::MAX), None] {
            for t in (0..DAY_SECONDS).step_by(7) {
                let t = f64::from(t) + 0.5;
                let here = sample(seed, bank(false), t);
                assert_eq!(here, sample(seed, bank(true), t + 3. * day));
                assert_eq!(here, sample(seed, bank(true), t - day));
                for value in [here.cloud, here.rain, here.snow, here.fog] {
                    assert!((0.0..=1.).contains(&value));
                }
                assert!(here.rain + here.snow <= here.cloud);
            }
        }
        assert_ne!(
            sample(Some(42), bank(false), 300.),
            sample(Some(0), bank(false), 300.)
        );
    }

    #[test]
    fn seed_42_can_have_rain_snow_and_a_dry_desert_at_once() {
        let crossing = |t| sample(Some(42), I64Vec2::ZERO, t);
        assert_eq!(crossing(35.), Weather::default());
        assert_eq!(crossing(80.).label(), "Clear");
        assert_eq!(crossing(200.).label(), "Cloudy");
        assert_eq!(crossing(300.).label(), "Rain");
        assert_eq!(crossing(548.).label(), "Fog");
        let snowlands = i64vec2(-168, 176);
        let desert = i64vec2(96, 96);
        assert_eq!(climate(42, snowlands).biome, Biome::Snowlands);
        assert_eq!(climate(42, desert).biome, Biome::Desert);
        assert_eq!(sample(Some(42), snowlands, 300.).label(), "Snow");
        for t in (0..DAY_SECONDS).step_by(11) {
            let dry = sample(Some(42), desert, f64::from(t));
            assert_eq!(dry.rain + dry.snow, 0.);
        }
    }

    #[test]
    fn fronts_build_and_clear_gradually_across_the_whole_day() {
        let day = f64::from(DAY_SECONDS);
        for p in [I64Vec2::ZERO, i64vec2(-168, 176), i64vec2(-48, 144)] {
            let at = |t| sample(Some(42), p, t);
            let mut last = at(day - 1.);
            for second in 0..DAY_SECONDS {
                let now = at(f64::from(second));
                assert!(difference(now, last) < 0.04);
                assert!(now.rain + now.snow <= now.cloud + f32::EPSILON);
                last = now;
            }
        }
    }

    #[test]
    fn no_step_at_negative_or_distant_region_edges_or_sunrise() {
        let edge = HORIZONTAL_LIMIT;
        for start in [i64vec2(-192, 48), i64vec2(edge - 200, -edge)] {
            for axis in [I64Vec2::X, I64Vec2::Y] {
                let mut varied = false;
                for i in 0..192 {
                    let p = start + i * axis;
                    let at = |t| sample(Some(42), p, t);
                    let delta = difference(at(300.), sample(Some(42), p + axis, 300.));
                    assert!(delta <= 0.032, "jump of {delta} at {p}");
                    varied |= delta > 0.;
                    assert!(difference(at(1199.99), at(0.01)) < 0.001);
                }
                assert!(varied);
            }
        }
    }
}
