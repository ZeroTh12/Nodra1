//! How much machine this is, and what a desktop organiser should ask of it.
//!
//! The same build ships to a 2012 laptop and to a 32-core workstation. Everything that runs
//! periodically (folder scans, wallpaper checks, cache trimming, ambient animation) has a rate
//! that is free on the second machine and measurable on the first, so the rate is a property of
//! the machine rather than a constant. This module holds the decision only — no Windows API — so
//! the policy can be tested on any host; `pecofence_platform::hardware` supplies the numbers.
//!
//! Deliberate bias: a machine is called low-end unless it clearly is not. Being wrong in that
//! direction costs a slightly slower refresh on a fast PC; being wrong the other way costs a
//! stutter on the machine least able to afford one.

/// The measured facts the tier is decided from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capability {
    /// Logical processors (`GetSystemInfo`'s `dwNumberOfProcessors`).
    pub cores: u32,
    /// Installed physical memory in mebibytes.
    pub memory_mb: u64,
    /// The GPU device fell back to WARP, or the compositor reported no hardware device: every
    /// frame is drawn on the CPU, which is the single most expensive thing that can be true of
    /// a machine running this app.
    pub software_rendered: bool,
}

impl Capability {
    /// Reads like a fast machine: four or more cores and at least 8 GB, on a real GPU.
    pub const fn is_roomy(&self) -> bool {
        self.cores >= 4 && self.memory_mb >= 8 * 1024 && !self.software_rendered
    }
}

/// The resource policy of this machine.
///
/// Every field is a number the rest of the app already uses; the tier only picks which value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tier {
    /// How long an idle desktop-watch tick may take before it reports: the safety net for
    /// changes no notification announced. Doubling it halves the wakeups for free.
    pub folder_check_ms: u32,
    /// The same for the wallpaper safety net.
    pub wallpaper_check_ms: u32,
    /// The same for the live-wallpaper comparison.
    pub verify_refresh_s: u64,
    /// Icon and crop texture budget. The cache is the largest thing this app can grow, and on a
    /// 4 GB machine every 10 MB of it is a page file the user's foreground app cannot have.
    pub bitmap_budget_mb: usize,
    /// Ambient (theme motion) frames per second: 12 is already near-free, but a CPU-only
    /// renderer has no headroom for "near-free".
    pub ambient_hz: u32,
    /// Whether glass effects may ask for the extra detail pass (refraction, dispersion). Dropped
    /// on software rendering, where each effect is a full-screen CPU pass.
    pub glass_detail: bool,
    /// How many icon workers run. Two is right for a spinning disk (more only seek against each
    /// other); a single-core machine should not run two threads that both want the core.
    pub icon_workers: usize,
}

impl Tier {
    /// The policy for `capability`.
    pub const fn for_capability(capability: Capability) -> Self {
        if capability.is_roomy() {
            Self::ROOMY
        } else {
            Self::LOW
        }
    }

    /// A machine with cores and memory to spare and a real GPU.
    pub const ROOMY: Self = Self {
        folder_check_ms: 2_000,
        wallpaper_check_ms: 5_000,
        verify_refresh_s: 10,
        bitmap_budget_mb: 96,
        ambient_hz: 12,
        glass_detail: true,
        icon_workers: 2,
    };

    /// An old machine: fewer wakeups, a much smaller cache, no extra glass passes, one icon
    /// worker, and a slower ambient animation. None of it changes what the app *does*, only how
    /// often it does it and how much it keeps in memory.
    pub const LOW: Self = Self {
        folder_check_ms: 5_000,
        wallpaper_check_ms: 15_000,
        verify_refresh_s: 30,
        bitmap_budget_mb: 32,
        ambient_hz: 6,
        glass_detail: false,
        icon_workers: 1,
    };
}

impl Default for Tier {
    fn default() -> Self {
        Self::ROOMY
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine(cores: u32, memory_mb: u64, software_rendered: bool) -> Capability {
        Capability {
            cores,
            memory_mb,
            software_rendered,
        }
    }

    #[test]
    fn a_typical_modern_desktop_is_roomy() {
        assert!(machine(8, 16 * 1024, false).is_roomy());
        assert_eq!(
            Tier::for_capability(machine(8, 16 * 1024, false)),
            Tier::ROOMY
        );
    }

    #[test]
    fn an_old_laptop_is_low_end() {
        // A 2012-era dual-core with 4 GB: the machine this tier exists for.
        let old = machine(2, 4 * 1024, false);
        assert!(!old.is_roomy());
        assert_eq!(Tier::for_capability(old), Tier::LOW);
    }

    #[test]
    fn software_rendering_makes_any_machine_low_end() {
        // Even a big machine on WARP pays for every frame on the CPU: the glass detail passes
        // are the first thing to go, whatever the core count says.
        let warp = machine(16, 32 * 1024, true);
        assert!(!warp.is_roomy());
        assert_eq!(Tier::for_capability(warp), Tier::LOW);
    }

    #[test]
    fn a_big_cpu_with_little_memory_is_low_end() {
        // Cores do not help a cache that has to be paged out.
        assert!(!machine(8, 4 * 1024, false).is_roomy());
    }

    #[test]
    fn a_roomy_core_count_with_just_under_the_memory_line_is_low_end() {
        assert!(!machine(4, 8 * 1024 - 1, false).is_roomy());
        assert!(machine(4, 8 * 1024, false).is_roomy());
    }

    /// A regression here (a budget or interval inverted) would be invisible in the app but would
    /// make every old machine worse than no tiering at all. The comparisons are between two
    /// `const` values, so the compiler folds them into a constant: this test is a compile-time
    /// assertion of the table above, which is exactly what it should be.
    const _: () = {
        assert!(Tier::LOW.folder_check_ms >= Tier::ROOMY.folder_check_ms);
        assert!(Tier::LOW.wallpaper_check_ms >= Tier::ROOMY.wallpaper_check_ms);
        assert!(Tier::LOW.verify_refresh_s >= Tier::ROOMY.verify_refresh_s);
        assert!(Tier::LOW.bitmap_budget_mb <= Tier::ROOMY.bitmap_budget_mb);
        assert!(Tier::LOW.ambient_hz <= Tier::ROOMY.ambient_hz);
        assert!(Tier::LOW.icon_workers <= Tier::ROOMY.icon_workers);
        assert!(!Tier::LOW.glass_detail || Tier::ROOMY.glass_detail);
    };
}
