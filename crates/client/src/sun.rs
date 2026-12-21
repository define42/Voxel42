//! Local daylight motion. Networking and a shared night cycle belong to 7.5.
use glam::{Vec3, vec3};

/// Azimuth is clockwise from north (-Z), altitude is above the horizon.
/// Keep the light away from the pole used as the shadow camera's up axis.
pub fn direction(azimuth: f32, elevation: f32) -> Vec3 {
    let (x, z) = azimuth.rem_euclid(360.).to_radians().sin_cos();
    let (y, horizontal) = elevation.clamp(3., 87.).to_radians().sin_cos();
    vec3(x * horizontal, y, -z * horizontal)
}

pub fn daylight(seconds: f32) -> Vec3 {
    // Start at the original low sun over the rift. Step in eighths of a
    // second to reuse stationary shadow maps between small changes in angle.
    let tick = (seconds * 8.).floor();
    let angle = tick.rem_euclid(8. * 1200.) * (360. / (8. * 1200.));
    direction(4.94 + angle, 9.2 + 27. * (1. - angle.to_radians().cos()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daylight_moves_continuously_around_the_compass_and_loops() {
        let start = daylight(0.);
        assert!(start.abs_diff_eq(vec3(0.085, 0.16, -0.9835), 0.001));
        assert_eq!(start, daylight(0.1));
        assert_eq!(start, daylight(1200.));
        assert!(daylight(300.).x > 0.7);
        assert!(daylight(600.).y > 0.85);
        assert!(daylight(900.).x < -0.7);
        for tick in 0..9600 {
            let time = tick as f32 * 0.125;
            let sun = daylight(time);
            assert!(sun.is_normalized() && sun.y > 0.);
            let step = sun.distance(daylight(time + 0.125));
            assert!(step > 0. && step < 0.001);
        }
    }

    #[test]
    fn fixed_sun_stays_clear_of_the_poles() {
        for elevation in [-100., 0., 90., 180.] {
            let sun = direction(-90., elevation);
            assert!(sun.x < 0. && sun.y > 0. && sun.y < 1.);
            assert_eq!(sun, direction(270., elevation));
        }
    }
}
