//! CPU topology: which logical processors are performance (P) cores and
//! which are efficiency (E) cores on hybrid CPUs (Intel 12th gen+, AMD with
//! compact cores). Windows reports an "efficiency class" per core; higher =
//! faster. On CPUs with one class every thread is a P thread.

use std::collections::HashMap;
use windows_sys::Win32::System::SystemInformation::{GetLogicalProcessorInformationEx, RelationProcessorCore};

/// Efficiency class per logical processor, keyed by (group, number in group).
pub fn efficiency_classes() -> HashMap<(u16, u8), u8> {
    let mut len = 0u32;
    unsafe { GetLogicalProcessorInformationEx(RelationProcessorCore, std::ptr::null_mut(), &mut len) };
    if len == 0 {
        return HashMap::new();
    }
    let mut buf = vec![0u8; len as usize];
    if unsafe { GetLogicalProcessorInformationEx(RelationProcessorCore, buf.as_mut_ptr() as *mut _, &mut len) } == 0 {
        return HashMap::new();
    }
    parse(&buf[..len as usize])
}

/// Parse SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX records (RelationProcessorCore).
///
/// Layout (x64): Relationship u32 @0, Size u32 @4, then PROCESSOR_RELATIONSHIP:
/// Flags u8 @8, EfficiencyClass u8 @9, Reserved[20] @10, GroupCount u16 @30,
/// GroupMask[] @32 as GROUP_AFFINITY { Mask u64 @0, Group u16 @8, Reserved[3] } (16 bytes each).
pub fn parse(buf: &[u8]) -> HashMap<(u16, u8), u8> {
    let u16_at = |b: &[u8], o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
    let u32_at = |b: &[u8], o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let u64_at = |b: &[u8], o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    let mut out = HashMap::new();
    let mut off = 0usize;
    while off + 32 <= buf.len() {
        let rec = &buf[off..];
        let size = u32_at(rec, 4) as usize;
        if size < 32 || off + size > buf.len() {
            break;
        }
        if u32_at(rec, 0) == RelationProcessorCore as u32 {
            let class = rec[9];
            let groups = u16_at(rec, 30) as usize;
            for g in 0..groups {
                let at = 32 + g * 16;
                if at + 16 > size {
                    break;
                }
                let mask = u64_at(rec, at);
                let group = u16_at(rec, at + 8);
                for bit in 0..64u8 {
                    if mask & (1u64 << bit) != 0 {
                        out.insert((group, bit), class);
                    }
                }
            }
        }
        off += size;
    }
    out
}

/// Whether the classes describe a hybrid CPU (more than one class).
pub fn is_hybrid(classes: &HashMap<(u16, u8), u8>) -> bool {
    let mut it = classes.values();
    it.next().is_some_and(|first| it.any(|c| c != first))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(class: u8, mask: u64) -> Vec<u8> {
        let mut r = vec![0u8; 48];
        r[0..4].copy_from_slice(&(RelationProcessorCore as u32).to_le_bytes());
        r[4..8].copy_from_slice(&48u32.to_le_bytes());
        r[9] = class;
        r[30..32].copy_from_slice(&1u16.to_le_bytes());
        r[32..40].copy_from_slice(&mask.to_le_bytes());
        r
    }

    #[test]
    fn parses_hybrid_layout() {
        // Two P cores with SMT (threads 0-3, class 1) and two E cores (4, 5, class 0).
        let mut buf = record(1, 0b0011);
        buf.extend(record(1, 0b1100));
        buf.extend(record(0, 0b1_0000));
        buf.extend(record(0, 0b10_0000));
        let m = parse(&buf);
        assert_eq!(m.len(), 6);
        assert_eq!((m[&(0, 0)], m[&(0, 3)], m[&(0, 4)], m[&(0, 5)]), (1, 1, 0, 0));
        assert!(is_hybrid(&m));
    }

    #[test]
    fn this_machine_reports_every_thread() {
        let m = efficiency_classes();
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        assert_eq!(m.len(), threads);
    }
}
