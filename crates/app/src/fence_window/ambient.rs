//! The ambient (non-interaction) animation of a custom theme: the slow breath of an active
//! fence and the drift of the background layer behind its icons.
//!
//! This is the only place in the application that draws while the pointer is still. It is
//! deliberately cheap and deliberately slow:
//!
//! * it runs at a **fixed 12 Hz**, not at vsync. A breath over five seconds and a background
//!   drifting over a minute are indistinguishable between 83 ms samples, and 12 Hz costs the
//!   GPU about a twelfth of a continuously animating window;
//! * it stops the moment the theme switch or the system preference turns animations off, and
//!   the draw then rests at a fixed phase so the fence still looks deliberate rather than
//!   flat;
//! * it only runs while the window is visible: a hidden or rolled fence asks for no frames.
//!
//! Nothing here is per-icon or per-item work — one sine sample and one gradient per draw.

use std::time::{Duration, Instant};

/// How often the ambient animation asks for a frame. 12 Hz: slow enough to be nearly free,
/// fast enough that a five-second breath moves in visibly smooth steps.
pub const FRAME_MS: u64 = 83;

/// The interval a low-end machine uses instead: 6 Hz. Half the frames for the same breath, and
/// on a machine where every frame is drawn on the CPU that is the difference between a probe
/// running smoothly and a probe that skips.
pub const FRAME_MS_LOW: u64 = 166;

/// The phase used when animations are off, so a static fence still shows the glow rather than
/// nothing at all. 0.5 is the middle of the breath's swing, not its peak.
const RESTING: f32 = 0.5;

/// The ambient animation state of one fence window.
#[derive(Debug)]
pub struct Ambient {
    /// The instant the breath phase was last anchored, so a long gap (a hidden window, a
    /// re-show) does not make the glow jump.
    anchor: Option<Instant>,
    /// When a frame was last asked for, which paces the animation: the frame clock runs at the
    /// compositor's rate, so asking every draw would animate at 60 Hz for no visible gain.
    last_request: Option<Instant>,
    /// The frame interval of this machine (`pecofence_core::tier::Tier::ambient_hz`).
    frame_ms: u64,
}

impl Default for Ambient {
    fn default() -> Self {
        Self {
            anchor: None,
            last_request: None,
            frame_ms: FRAME_MS,
        }
    }
}

impl Ambient {
    /// The breath phase in `0..=1`, or `None` when animations are off.
    ///
    /// `enabled` is the caller's combined switch (theme `[motion].enabled` **and** the system's
    /// reduced-motion preference); when it is false nothing animates and the caller uses
    /// [`Self::resting_phase`] instead.
    pub fn breath_phase(&mut self, now: Instant, enabled: bool, period_ms: u32) -> Option<f32> {
        if !enabled || period_ms == 0 {
            return None;
        }
        let period = Duration::from_millis(period_ms.max(4000) as u64);
        let anchor = *self.anchor.get_or_insert(now);
        // Keep the anchor fresh so the phase never accumulates float error over a long run.
        if now.duration_since(anchor) > period {
            self.anchor = Some(now);
        }
        let elapsed = now.duration_since(self.anchor.unwrap_or(now));
        let t = elapsed.as_secs_f32() / period.as_secs_f32();
        // One full ease-in-out swing per period: a sine sampled 0..1, kept clear of the ends so
        // the glow never reaches a full stop (which reads as a flicker).
        Some(0.5 - 0.5 * (t * std::f32::consts::TAU).cos())
    }

    /// The phase to draw when animations are off.
    pub fn resting_phase(&self) -> f32 {
        RESTING
    }

    /// Where the backdrop drift is in its cycle, `0..1`, or `None` when it is not running.
    ///
    /// Unlike the breath it does not swing: a wash that slides across the plate and starts
    /// over reads as a slow current, which is the point. The cycle is anchored on the same
    /// instant as the breath so the two never race each other.
    pub fn drift_phase(&mut self, now: Instant, enabled: bool, period_s: f32) -> Option<f32> {
        if !enabled || period_s <= 0.0 {
            return None;
        }
        let period = Duration::from_secs_f32(period_s.max(30.0));
        let anchor = *self.anchor.get_or_insert(now);
        if now.duration_since(anchor) > period {
            self.anchor = Some(now);
        }
        let elapsed = now.duration_since(self.anchor.unwrap_or(now));
        Some((elapsed.as_secs_f32() / period.as_secs_f32()).fract())
    }

    /// Re-anchors the phase, called when the window is shown again after being hidden so the
    /// breath resumes from its resting point instead of wherever it was.
    pub fn reset(&mut self) {
        self.anchor = None;
        self.last_request = None;
    }

    /// Slows this animation to `hz` frames a second (the low-end tier asks for 6). Clamped so a
    /// bad value cannot stop the animation or turn it into the 60 Hz it exists to avoid.
    pub fn set_hz(&mut self, hz: u32) {
        let hz = hz.clamp(1, 60);
        self.frame_ms = if hz == 6 {
            FRAME_MS_LOW
        } else {
            1000 / hz as u64
        };
    }

    /// The frame interval this instance asks for.
    pub fn frame_interval(&self) -> Duration {
        Duration::from_millis(self.frame_ms)
    }

    /// Whether the next ambient frame is due, updating the pacing clock.
    ///
    /// The frame clock itself runs at the compositor's cadence, so a draw that requested every
    /// time would animate at 60 Hz — invisible for a five-second breath and seven times the
    /// cost. This returns true at most once per [`FRAME_MS`].
    pub fn wants_frame(&mut self, now: Instant) -> bool {
        let due = match self.last_request {
            Some(last) => now.duration_since(last) >= self.frame_interval(),
            None => true,
        };
        if due {
            self.last_request = Some(now);
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disabled_switch_yields_no_phase() {
        let mut ambient = Ambient::default();
        assert_eq!(
            ambient.breath_phase(Instant::now(), false, 5000),
            None,
            "animations off must not animate"
        );
        assert_eq!(ambient.resting_phase(), RESTING);
    }

    #[test]
    fn the_phase_stays_inside_zero_to_one_and_swings() {
        let mut ambient = Ambient::default();
        let start = Instant::now();
        let mut low = 1.0_f32;
        let mut high = 0.0_f32;
        // Sample one full period at the animation's own frame interval.
        for i in 0..=70 {
            let now = start + Duration::from_millis(i * FRAME_MS);
            let phase = ambient.breath_phase(now, true, 5000).expect("enabled");
            assert!((0.0..=1.0).contains(&phase), "phase out of range: {phase}");
            low = low.min(phase);
            high = high.max(phase);
        }
        // It really swings: a fixed value would defeat the point of a breath.
        assert!(high - low > 0.85, "breath swing too small: {low}..{high}");
    }

    #[test]
    fn a_period_under_the_floor_is_lifted_instead_of_speeding_up() {
        // A theme asking for 1 s must not flicker: the floor is four seconds.
        let mut ambient = Ambient::default();
        let start = Instant::now();
        let phase_short = ambient.breath_phase(start + Duration::from_millis(250), true, 1000);
        let phase_floor = ambient.breath_phase(start + Duration::from_millis(250), true, 4000);
        assert_eq!(
            phase_short, phase_floor,
            "a too-short period must behave as the floor, not run faster"
        );
    }

    #[test]
    fn frames_are_paced_at_twelve_hertz() {
        // The frame clock runs at the compositor's cadence; drawing to it would animate at
        // 60 Hz for no visible gain on a five-second breath.
        let mut ambient = Ambient::default();
        let start = Instant::now();
        assert!(ambient.wants_frame(start), "the first frame is due at once");
        assert!(
            !ambient.wants_frame(start + Duration::from_millis(FRAME_MS - 1)),
            "a frame inside the interval must wait"
        );
        assert!(
            ambient.wants_frame(start + Duration::from_millis(FRAME_MS)),
            "the frame after the interval is due"
        );
    }

    #[test]
    fn a_resumed_window_asks_for_a_frame_immediately() {
        let mut ambient = Ambient::default();
        let start = Instant::now();
        assert!(ambient.wants_frame(start));
        ambient.reset();
        assert!(
            ambient.wants_frame(start + Duration::from_millis(1)),
            "coming back from hidden must not wait out the old interval"
        );
    }
}
