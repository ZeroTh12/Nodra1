//! What this machine is: logical processors and installed memory.
//!
//! Only the measurement lives here; what to do about it is
//! [`pecofence_core::tier::Tier::for_capability`], which is testable anywhere.
//!
//! `GlobalMemoryStatusEx` is used instead of `GetPhysicallyInstalledSystemMemory` on purpose:
//! the latter is exact but is documented to fail on a few machines, and the tier only needs to
//! know whether there is 4 GB or 8 GB, not how many bytes.

use pecofence_core::tier::{Capability, Tier};

/// `MEMORYSTATUSEX`, which the generated bindings for this crate do not carry.
#[repr(C)]
struct MemoryStatusEx {
    length: u32,
    memory_load: u32,
    total_physical: u64,
    available_physical: u64,
    total_page_file: u64,
    available_page_file: u64,
    total_virtual: u64,
    available_virtual: u64,
    available_extended_virtual: u64,
}

windows_core::link!("kernel32.dll" "system" fn GlobalMemoryStatusEx(buffer: *mut MemoryStatusEx) -> windows_core::BOOL);

/// Total installed physical memory in mebibytes, or 0 when Windows will not say.
pub fn installed_memory_mb() -> u64 {
    let mut status = MemoryStatusEx {
        length: size_of::<MemoryStatusEx>() as u32,
        memory_load: 0,
        total_physical: 0,
        available_physical: 0,
        total_page_file: 0,
        available_page_file: 0,
        total_virtual: 0,
        available_virtual: 0,
        available_extended_virtual: 0,
    };
    // SAFETY: the structure is sized and zeroed above; the call only writes into it.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    if !ok.as_bool() {
        return 0;
    }
    status.total_physical / (1024 * 1024)
}

/// Logical processors, or 1 when Windows will not say (a wrong answer of 1 only makes the app
/// more careful).
pub fn logical_processors() -> u32 {
    std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(1)
}

/// This machine's capability, with `software_rendered` from the caller (only the renderer knows
/// whether it fell back to WARP).
pub fn capability(software_rendered: bool) -> Capability {
    Capability {
        cores: logical_processors(),
        memory_mb: installed_memory_mb(),
        software_rendered,
    }
}

/// The resource policy for this machine.
pub fn tier(software_rendered: bool) -> Tier {
    Tier::for_capability(capability(software_rendered))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_machine_reports_a_plausible_amount_of_memory() {
        // Below 512 MB Windows would not be running a desktop at all; above 4 TB is not a PC.
        let mb = installed_memory_mb();
        assert!(
            mb == 0 || (512..=4 * 1024 * 1024).contains(&mb),
            "reported {mb} MB"
        );
    }

    #[test]
    fn a_tier_can_be_chosen_for_this_machine() {
        let tier = tier(false);
        assert!(tier.bitmap_budget_mb >= 32);
        assert!(tier.icon_workers >= 1);
    }

    #[test]
    fn software_rendering_selects_the_low_tier() {
        assert!(!tier(true).glass_detail);
    }
}
