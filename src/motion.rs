//! Motion curves, with no GTK: easing functions, a damped spring, and a
//! decaying shake. The UI samples them once per frame from the frame clock.

/// Fast start, gentle stop. Used for most movement.
pub fn ease_out_cubic(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Faster start and a longer, softer landing than cubic.
pub fn ease_out_expo(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    if t >= 1.0 { 1.0 } else { 1.0 - 2f64.powf(-10.0 * t) }
}

/// A side-to-side shake that starts and ends at rest: three and a half
/// swings, each smaller than the last. Returns −1 to 1.
pub fn shake(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    (t * std::f64::consts::TAU * 3.5).sin() * (1.0 - t).powi(2)
}

/// A mass on a spring with damping, moving from 0 to 1 from rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub stiffness: f64,
    pub damping: f64,
    pub mass: f64,
}

impl Spring {
    /// A small overshoot, about 6%, that settles quickly. For things that land.
    pub const LANDING: Spring = Spring { stiffness: 380.0, damping: 26.0, mass: 1.0 };

    /// Critically damped: as fast as possible with no overshoot.
    pub const FIRM: Spring = Spring { stiffness: 500.0, damping: 2.0 * 22.360679774997898, mass: 1.0 };

    fn omega(&self) -> f64 {
        (self.stiffness / self.mass).sqrt()
    }

    /// Damping ratio: below 1 overshoots, 1 is critical, above 1 creeps.
    pub fn ratio(&self) -> f64 {
        self.damping / (2.0 * (self.stiffness * self.mass).sqrt())
    }

    /// Position at `t` seconds.
    pub fn at(&self, t: f64) -> f64 {
        if t <= 0.0 {
            return 0.0;
        }
        let w0 = self.omega();
        let z = self.ratio();
        if (z - 1.0).abs() < 1e-9 {
            1.0 - (-w0 * t).exp() * (1.0 + w0 * t)
        } else if z < 1.0 {
            let wd = w0 * (1.0 - z * z).sqrt();
            1.0 - (-z * w0 * t).exp() * ((wd * t).cos() + (z * w0 / wd) * (wd * t).sin())
        } else {
            let s = (z * z - 1.0).sqrt();
            let r1 = -w0 * (z - s);
            let r2 = -w0 * (z + s);
            1.0 + (r2 * (r1 * t).exp() - r1 * (r2 * t).exp()) / (r1 - r2)
        }
    }

    /// Seconds until the spring stays within `eps` of 1 for good.
    pub fn settle_time(&self, eps: f64) -> f64 {
        let w0 = self.omega();
        let z = self.ratio();
        if z < 1.0 - 1e-9 {
            // The motion stays inside an exponential envelope.
            let wd = w0 * (1.0 - z * z).sqrt();
            let amp = (1.0 + (z * w0 / wd).powi(2)).sqrt();
            ((amp / eps).ln() / (z * w0)).max(0.0)
        } else {
            // No overshoot: the first time within eps is the last.
            let mut t = 0.0;
            while 1.0 - self.at(t) > eps && t < 10.0 {
                t += 0.001;
            }
            t
        }
    }
}

/// Progress of a timed animation that started at `start` (µs) and lasts
/// `duration` (µs), from 0 to 1.
pub fn progress(start: i64, duration: i64, now: i64) -> f64 {
    if duration <= 0 {
        return 1.0;
    }
    ((now - start) as f64 / duration as f64).clamp(0.0, 1.0)
}

/// Linear interpolation.
pub fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_ends_where_it_should() {
        for f in [ease_out_cubic, ease_out_expo] {
            assert_eq!(f(0.0), 0.0);
            assert_eq!(f(1.0), 1.0);
            assert!(f(0.5) > 0.5, "ease-out is ahead of linear at the middle");
            assert_eq!(f(-1.0), 0.0);
            assert_eq!(f(2.0), 1.0);
            let mut last = 0.0;
            for i in 0..=100 {
                let v = f(i as f64 / 100.0);
                assert!(v >= last);
                last = v;
            }
        }
    }

    #[test]
    fn shake_starts_and_ends_at_rest() {
        assert!(shake(0.0).abs() < 1e-12);
        assert!(shake(1.0).abs() < 1e-12);
        let peak = (0..=100).map(|i| shake(i as f64 / 100.0).abs()).fold(0.0, f64::max);
        assert!(peak > 0.5 && peak <= 1.0, "{peak}");
        // Later swings are smaller.
        assert!(shake(0.07).abs() > shake(0.64).abs());
    }

    #[test]
    fn spring_settles_within_its_settle_time() {
        for s in [Spring::LANDING, Spring::FIRM, Spring { stiffness: 200.0, damping: 40.0, mass: 1.0 }] {
            let eps = 0.005;
            let t = s.settle_time(eps);
            assert!(t > 0.0 && t < 1.0, "{s:?}: {t}");
            assert_eq!(s.at(0.0), 0.0);
            for i in 0..2000 {
                let x = s.at(t + i as f64 * 0.001);
                assert!((1.0 - x).abs() <= eps + 1e-9, "{s:?} at {}: {x}", t + i as f64 * 0.001);
            }
        }
    }

    #[test]
    fn landing_overshoots_a_little_and_firm_does_not() {
        let max = |s: Spring| (0..1000).map(|i| s.at(i as f64 * 0.001)).fold(0.0, f64::max);
        let landing = max(Spring::LANDING);
        assert!(landing > 1.02 && landing < 1.1, "{landing}");
        assert!(max(Spring::FIRM) <= 1.0 + 1e-9);
        assert!((Spring::FIRM.ratio() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn progress_is_clamped() {
        assert_eq!(progress(1000, 200, 900), 0.0);
        assert_eq!(progress(1000, 200, 1100), 0.5);
        assert_eq!(progress(1000, 200, 5000), 1.0);
        assert_eq!(progress(1000, 0, 1000), 1.0);
    }
}
