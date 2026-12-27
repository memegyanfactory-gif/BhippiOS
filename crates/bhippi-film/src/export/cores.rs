//! Which part of the processor the export process uses.
//!
//! Some processors are two in one: each half has a store close by that the
//! other half only reaches the long way round. Those who draw a picture
//! together hand it to each other all the time, and are quicker when they sit
//! side by side. The other half is left to whoever works here meanwhile.

/// Halves of six cores with two threads each are still quicker alone. Smaller
/// ones were never tried.
const ENOUGH: usize = 12;

/// A thread of the processor: its number, and the store it is close to.
type Core = (u32, (u16, u8));

/// The second one of two equal halves, if this processor has them.
fn half(all: &[Core]) -> Option<Vec<u32>> {
    let mut stores: Vec<_> = all.iter().map(|c| c.1).collect();
    stores.sort_unstable();
    stores.dedup();
    let [first, second] = stores[..] else { return None };
    let of = |store| all.iter().filter(|c| c.1 == store).map(|c| c.0).collect::<Vec<_>>();
    let (first, second) = (of(first), of(second));
    (first.len() == second.len() && second.len() >= ENOUGH).then_some(second)
}

/// From now on this process stays in one half, where that helps.
pub fn keep_together() {
    #[cfg(windows)]
    if let Some(half) = half(&windows::cores()) {
        windows::keep(&half);
    }
}

#[cfg(windows)]
mod windows {
    use ::windows::Win32::System::SystemInformation::{
        CpuSetInformation, GetSystemCpuSetInformation, SYSTEM_CPU_SET_INFORMATION,
    };
    use ::windows::Win32::System::Threading::{GetCurrentProcess, SetProcessDefaultCpuSets};

    use super::Core;

    pub fn cores() -> Vec<Core> {
        const ONE: usize = size_of::<SYSTEM_CPU_SET_INFORMATION>();
        let mut bytes = 0;
        // SAFETY: with no room it only says how much there must be.
        let _ = unsafe { GetSystemCpuSetInformation(None, 0, &mut bytes, None, None) };
        let mut all = vec![SYSTEM_CPU_SET_INFORMATION::default(); bytes as usize / ONE];
        let room = (all.len() * ONE) as u32;
        // SAFETY: there is so much room.
        let went = unsafe {
            GetSystemCpuSetInformation(Some(all.as_mut_ptr()), room, &mut bytes, None, None)
        };
        // Entries of another length are from a Windows that is not known here.
        if !went.as_bool() || all.iter().any(|c| c.Size as usize != ONE) {
            return Vec::new();
        }
        let known = all.iter().filter(|c| c.Type == CpuSetInformation);
        // SAFETY: its type says which part of the union it is.
        let known = known.map(|c| unsafe { c.Anonymous.CpuSet });
        known.map(|c| (c.Id, (c.Group, c.LastLevelCacheIndex))).collect()
    }

    pub fn keep(cores: &[u32]) {
        // SAFETY: this process's own handle. When it is refused, all of the
        // processor is used, as before.
        let _ = unsafe { SetProcessDefaultCpuSets(GetCurrentProcess(), Some(cores)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// So many threads at each store.
    fn processor(stores: &[usize]) -> Vec<Core> {
        let each = stores.iter().enumerate();
        let all = each.flat_map(|(i, n)| std::iter::repeat_n((0, i as u8), *n));
        all.enumerate().map(|(i, store)| (0x100 + i as u32, store)).collect()
    }

    #[test]
    fn only_two_large_and_equal_halves_are_taken_apart() {
        let half = |stores: &[usize]| half(&processor(stores)).map(|h| (h[0], h.len()));
        assert_eq!(half(&[16, 16]), Some((0x110, 16)));
        assert_eq!(half(&[12, 12]), Some((0x10c, 12)));
        for whole in [&[][..], &[16], &[32], &[4, 4], &[8, 16], &[24, 2], &[16, 16, 16, 16]] {
            assert_eq!(half(whole), None, "{whole:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn this_processor_says_what_it_is() {
        let all = windows::cores();
        assert!(all.len() >= std::thread::available_parallelism().unwrap().get());
        println!("{} threads, half: {:x?}", all.len(), half(&all));
    }
}
