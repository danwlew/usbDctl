//! Windows sensors the same way Task Manager reads them: PDH performance
//! counters plus the D3DKMT kernel-graphics calls (GPU temperature and
//! memory sizes). No admin rights or extra software required.

use std::collections::BTreeMap;
use std::ptr::null_mut;
use windows_sys::Win32::System::Performance::*;

const PDH_MORE_DATA: u32 = 0x800007D2;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// A PDH query with a set of (possibly wildcard) counters.
pub struct Pdh {
    query: PDH_HQUERY,
    counters: Vec<PDH_HCOUNTER>,
}

// The query handle is only used from one thread at a time.
unsafe impl Send for Pdh {}

impl Pdh {
    /// Counter paths use English names (`\Processor Information(_Total)\...`).
    pub fn new(paths: &[&str]) -> Option<Self> {
        let mut query: PDH_HQUERY = Default::default();
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } != 0 {
            return None;
        }
        let mut counters = Vec::new();
        for p in paths {
            let mut c: PDH_HCOUNTER = Default::default();
            let w = wide(p);
            if unsafe { PdhAddEnglishCounterW(query, w.as_ptr(), 0, &mut c) } != 0 {
                c = Default::default(); // counter set missing on this machine
            }
            counters.push(c);
        }
        unsafe { PdhCollectQueryData(query) };
        Some(Self { query, counters })
    }

    pub fn collect(&mut self) {
        unsafe { PdhCollectQueryData(self.query) };
    }

    /// All instances of counter `idx` as (instance name, value).
    pub fn values(&self, idx: usize) -> Vec<(String, f64)> {
        let c = self.counters[idx];
        if c == Default::default() {
            return Vec::new();
        }
        let fmt = PDH_FMT_DOUBLE | 0x8000; // PDH_FMT_NOCAP100
        let (mut size, mut count) = (0u32, 0u32);
        let r = unsafe { PdhGetFormattedCounterArrayW(c, fmt, &mut size, &mut count, null_mut()) };
        if r != PDH_MORE_DATA || size == 0 {
            return Vec::new();
        }
        // u64 storage keeps the item array 8-byte aligned.
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        if unsafe { PdhGetFormattedCounterArrayW(c, fmt, &mut size, &mut count, items) } != 0 {
            return Vec::new();
        }
        let items = unsafe { std::slice::from_raw_parts(items, count as usize) };
        items
            .iter()
            .filter(|i| i.FmtValue.CStatus == 0 || i.FmtValue.CStatus == 1) // VALID / NEW_DATA
            .map(|i| {
                let name = unsafe {
                    let mut n = 0;
                    while *i.szName.add(n) != 0 {
                        n += 1;
                    }
                    String::from_utf16_lossy(std::slice::from_raw_parts(i.szName, n))
                };
                (name, unsafe { i.FmtValue.Anonymous.doubleValue })
            })
            .collect()
    }

    pub fn total(&self, idx: usize) -> Option<f64> {
        self.values(idx).first().map(|v| v.1)
    }
}

impl Drop for Pdh {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

/// Parse the LUID out of a GPU counter instance name
/// (`pid_123_luid_0x00000000_0x0000DAE8_phys_0_eng_3_engtype_Copy`).
pub fn parse_luid(instance: &str) -> Option<(u32, i32)> {
    let rest = &instance[instance.find("luid_0x")? + 7..];
    let high = u32::from_str_radix(rest.get(..8)?, 16).ok()? as i32;
    let rest = rest.get(8..)?.strip_prefix("_0x")?;
    let low = u32::from_str_radix(rest.get(..8)?, 16).ok()?;
    Some((low, high))
}

/// `..._eng_3_engtype_Copy` -> (3, "Copy")
pub fn parse_engine(instance: &str) -> Option<(u32, String)> {
    let i = instance.find("_eng_")? + 5;
    let rest = &instance[i..];
    let (num, ty) = rest.split_once("_engtype_")?;
    Some((num.parse().ok()?, ty.to_string()))
}

/// Per-adapter engine utilisation: max over engines of the per-engine sum
/// across processes (what Task Manager shows as the adapter's "Utilization").
pub fn engine_usage(values: &[(String, f64)]) -> BTreeMap<(u32, i32), AdapterUsage> {
    let mut per_engine: BTreeMap<((u32, i32), u32), (String, f64)> = BTreeMap::new();
    for (name, v) in values {
        if let (Some(luid), Some((eng, ty))) = (parse_luid(name), parse_engine(name)) {
            let e = per_engine.entry((luid, eng)).or_insert((ty, 0.0));
            e.1 += v;
        }
    }
    let mut out: BTreeMap<(u32, i32), AdapterUsage> = BTreeMap::new();
    for ((luid, _), (ty, v)) in per_engine {
        let a = out.entry(luid).or_default();
        a.max = a.max.max(v.min(100.0));
        a.types.insert(ty.to_ascii_lowercase());
    }
    out
}

#[derive(Debug, Default)]
pub struct AdapterUsage {
    pub max: f64,
    pub types: std::collections::BTreeSet<String>,
}

impl AdapterUsage {
    /// GPU: has 3D plus copy/video engines. NPU: compute engines only.
    pub fn is_gpu(&self) -> bool {
        self.types.contains("3d") && self.types.contains("copy")
    }
    pub fn is_npu(&self) -> bool {
        !self.types.is_empty() && self.types.iter().all(|t| t.starts_with("compute"))
    }
}

/// D3DKMT (gdi32) - undocumented-in-SDK but stable since Windows 10 20H1;
/// Task Manager and System Informer read GPU temperature this way.
pub mod d3dkmt {
    use std::ffi::c_void;

    #[repr(C)]
    struct OpenFromLuid {
        luid_low: u32,
        luid_high: i32,
        h_adapter: u32,
    }
    #[repr(C)]
    struct QueryAdapterInfo {
        h_adapter: u32,
        ty: u32,
        data: *mut c_void,
        size: u32,
    }
    #[repr(C)]
    struct CloseAdapter {
        h_adapter: u32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct PerfData {
        physical_adapter_index: u32,
        memory_frequency: u64,
        max_memory_frequency: u64,
        max_memory_frequency_oc: u64,
        memory_bandwidth: u64,
        pcie_bandwidth: u64,
        fan_rpm: u32,
        power: u32,
        temperature: u32, // deci-Celsius
        power_state_override: u8,
    }
    #[repr(C)]
    #[derive(Default, Debug, Clone, Copy)]
    pub struct SegmentSize {
        pub dedicated_video: u64,
        pub dedicated_system: u64,
        pub shared_system: u64,
    }

    #[repr(C)]
    struct RegistryInfo {
        adapter_string: [u16; 260],
        bios_string: [u16; 260],
        dac_type: [u16; 260],
        chip_type: [u16; 260],
    }

    const KMTQAITYPE_GETSEGMENTSIZE: u32 = 3;
    const KMTQAITYPE_ADAPTERREGISTRYINFO: u32 = 8;
    const KMTQAITYPE_NODEPERFDATA: u32 = 61;
    const KMTQAITYPE_ADAPTERPERFDATA: u32 = 62;

    #[repr(C)]
    #[derive(Default)]
    struct NodePerfData {
        node_ordinal: u32,
        physical_adapter_index: u32,
        frequency: u64, // Hz
        max_frequency: u64,
        max_frequency_oc: u64,
        voltage: u32,
        voltage_max: u32,
        voltage_max_oc: u32,
        max_transition_latency: u64,
    }

    /// Current and maximum clock (MHz) of engine `node` (0 = 3D on most GPUs).
    pub fn node_clock(luid: (u32, i32), node: u32) -> Option<(f32, f32)> {
        let mut n = NodePerfData { node_ordinal: node, ..Default::default() };
        (query(luid, KMTQAITYPE_NODEPERFDATA, &mut n) && n.frequency > 0)
            .then(|| (n.frequency as f32 / 1e6, n.max_frequency as f32 / 1e6))
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn D3DKMTOpenAdapterFromLuid(p: *mut OpenFromLuid) -> i32;
        fn D3DKMTQueryAdapterInfo(p: *mut QueryAdapterInfo) -> i32;
        fn D3DKMTCloseAdapter(p: *mut CloseAdapter) -> i32;
    }

    fn query<T>(luid: (u32, i32), ty: u32, out: &mut T) -> bool {
        unsafe {
            let mut o = OpenFromLuid { luid_low: luid.0, luid_high: luid.1, h_adapter: 0 };
            if D3DKMTOpenAdapterFromLuid(&mut o) != 0 {
                return false;
            }
            let mut q = QueryAdapterInfo {
                h_adapter: o.h_adapter,
                ty,
                data: out as *mut T as *mut c_void,
                size: std::mem::size_of::<T>() as u32,
            };
            let ok = D3DKMTQueryAdapterInfo(&mut q) == 0;
            D3DKMTCloseAdapter(&mut CloseAdapter { h_adapter: o.h_adapter });
            ok
        }
    }

    /// GPU temperature in °C, if the driver reports one.
    pub fn temperature(luid: (u32, i32)) -> Option<f32> {
        let mut p = PerfData::default();
        (query(luid, KMTQAITYPE_ADAPTERPERFDATA, &mut p) && p.temperature > 0)
            .then(|| p.temperature as f32 / 10.0)
    }

    /// Adapter name as shown by Device Manager / Task Manager.
    pub fn name(luid: (u32, i32)) -> Option<String> {
        let mut r = RegistryInfo { adapter_string: [0; 260], bios_string: [0; 260], dac_type: [0; 260], chip_type: [0; 260] };
        if !query(luid, KMTQAITYPE_ADAPTERREGISTRYINFO, &mut r) {
            return None;
        }
        let n = r.adapter_string.iter().position(|&c| c == 0).unwrap_or(260);
        let s = String::from_utf16_lossy(&r.adapter_string[..n]).trim().to_string();
        (!s.is_empty()).then_some(s)
    }

    pub fn segment_size(luid: (u32, i32)) -> Option<SegmentSize> {
        let mut s = SegmentSize::default();
        query(luid, KMTQAITYPE_GETSEGMENTSIZE, &mut s).then_some(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gpu_instance_names() {
        let n = "pid_4242_luid_0x00000000_0x0000DAE8_phys_0_eng_3_engtype_Video Codec 0";
        assert_eq!(parse_luid(n), Some((0xDAE8, 0)));
        assert_eq!(parse_engine(n), Some((3, "Video Codec 0".into())));
    }
}
