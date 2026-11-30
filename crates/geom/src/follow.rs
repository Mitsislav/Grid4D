//! Following a target over time (step 18.8, `docs/reference/mograph-history.md`):
//! the Delay effector's and the Delay field layer's maths — a share of the
//! way each frame, or a damped spring stepped at fixed sub-steps, so the
//! same frames always give the same result.

use glam::Vec3;

/// How a value follows its target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FollowMode {
    /// A share (the strength) of the way each frame.
    #[default]
    Blend,
    /// The mean of the target over the last frames (the effector only; a
    /// field layer blends).
    Average,
    /// A damped spring: it overshoots and settles.
    Spring,
}

impl FollowMode {
    pub const ALL: [Self; 3] = [Self::Blend, Self::Average, Self::Spring];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Blend => "Blend",
            Self::Average => "Average",
            Self::Spring => "Spring",
        }
    }
}

/// How something follows its target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Follow {
    pub mode: FollowMode,
    /// Blend: the share of the way per frame (1: no delay); Spring: its
    /// stiffness (0 – 1).
    pub strength: f32,
    /// Spring: how quickly the overshoot dies (0 – 1).
    pub damping: f32,
    /// Average: over how many frames (1 – [`Follow::MAX_FRAMES`]).
    pub frames: u32,
}

impl Default for Follow {
    fn default() -> Self {
        Self {
            mode: FollowMode::Blend,
            strength: 0.5,
            damping: 0.2,
            frames: 10,
        }
    }
}

/// Spring steps per frame.
const SUB_STEPS: u32 = 4;

impl Follow {
    /// Most frames an Average reaches back.
    pub const MAX_FRAMES: u32 = 100;

    /// The spring's angular frequency (rad/s) from the strength: 0.25 Hz at
    /// 0, 5 Hz at 1.
    fn omega(&self) -> f32 {
        std::f32::consts::TAU * (0.25 + self.strength.clamp(0.0, 1.0) * 4.75)
    }

    /// One frame (`dt` seconds) of following `target` from `value` moving at
    /// `velocity` (Average acts as Blend here): the new value and velocity.
    #[must_use]
    pub fn step(&self, value: Vec3, velocity: Vec3, target: Vec3, dt: f32) -> (Vec3, Vec3) {
        match self.mode {
            FollowMode::Blend | FollowMode::Average => {
                let next = value + (target - value) * self.strength.clamp(0.0, 1.0);
                (next, Vec3::ZERO)
            }
            FollowMode::Spring => {
                let (omega, zeta) = (self.omega(), self.damping.clamp(0.0, 1.0));
                let h = (dt.max(0.0) / SUB_STEPS as f32).min(0.05);
                let (mut p, mut v) = (value, velocity);
                for _ in 0..SUB_STEPS {
                    let a = (target - p) * omega * omega - v * (2.0 * zeta * omega);
                    v += a * h;
                    p += v * h;
                }
                (p, v)
            }
        }
    }

    /// [`Follow::step`] for one number.
    #[must_use]
    pub fn step_scalar(&self, value: f32, velocity: f32, target: f32, dt: f32) -> (f32, f32) {
        let (p, v) = self.step(Vec3::splat(value), Vec3::splat(velocity), Vec3::splat(target), dt);
        (p.x, v.x)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blend_closes_a_share_and_a_spring_overshoots_then_settles() {
        let blend = Follow::default();
        let (half, _) = blend.step(Vec3::ZERO, Vec3::ZERO, Vec3::X * 10.0, 1.0 / 30.0);
        assert_eq!(half, Vec3::X * 5.0);
        let spring = Follow {
            mode: FollowMode::Spring,
            strength: 0.5,
            damping: 0.1,
            ..Follow::default()
        };
        let (mut p, mut v, mut peak) = (0.0f32, 0.0f32, 0.0f32);
        for _ in 0..300 {
            (p, v) = spring.step_scalar(p, v, 1.0, 1.0 / 30.0);
            peak = peak.max(p);
        }
        assert!(peak > 1.2, "overshoots: {peak}");
        assert!((p - 1.0).abs() < 1e-3 && v.abs() < 1e-2, "settles: {p} {v}");
        // Deterministic.
        let again = (0..300).fold((0.0f32, 0.0f32), |(p, v), _| spring.step_scalar(p, v, 1.0, 1.0 / 30.0));
        assert_eq!(again, (p, v));
    }
}
