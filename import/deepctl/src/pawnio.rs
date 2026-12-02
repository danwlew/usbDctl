//! Temperatura i moc CPU wprost przez sterownik PawnIO (bez LibreHardwareMonitor).
//!
//! PawnIO (https://pawnio.eu) wykonuje tylko moduły podpisane przez autora. Wbudowane są
//! dwa oficjalne moduły z PawnIO.Modules 0.2.12 (LGPL-2.1, assets/pawnio/COPYING):
//! IntelMSR (rejestry MSR Intela) i AMDFamily17 (MSR i SMN Ryzenów, rodziny 17h–1Ah).
//! Otwarcie sterownika wymaga uprawnień administratora — robi to `deepctl-sensors.exe`.

use std::time::Instant;

pub const INTEL_MSR: &[u8] = include_bytes!("../assets/pawnio/IntelMSR.bin");
pub const AMD_FAMILY17: &[u8] = include_bytes!("../assets/pawnio/AMDFamily17.bin");

// Intel
const MSR_IA32_PACKAGE_THERM_STATUS: u64 = 0x1B1;
const MSR_IA32_TEMPERATURE_TARGET: u64 = 0x1A2;
const MSR_RAPL_POWER_UNIT: u64 = 0x606;
const MSR_PKG_ENERGY_STATUS: u64 = 0x611;
// AMD Zen
const AMD_MSR_PWR_UNIT: u64 = 0xC001_0299;
const AMD_MSR_PKG_ENERGY_STAT: u64 = 0xC001_029B;
const AMD_SMN_THM_TCON_CUR_TMP: u64 = 0x0005_9800;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vendor {
    Intel,
    /// AMD rodzina 17h–1Ah (Zen 1–5)
    AmdZen,
    Other,
}

/// Producent i rodzina procesora z instrukcji CPUID (bez sterownika).
pub fn cpu_vendor() -> Vendor {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::__cpuid;
        let v = __cpuid(0);
        let mut id = [0u8; 12];
        id[..4].copy_from_slice(&v.ebx.to_le_bytes());
        id[4..8].copy_from_slice(&v.edx.to_le_bytes());
        id[8..].copy_from_slice(&v.ecx.to_le_bytes());
        let eax = __cpuid(1).eax;
        let mut family = (eax >> 8) & 0xF;
        if family == 0xF {
            family += (eax >> 20) & 0xFF;
        }
        match &id {
            b"GenuineIntel" => Vendor::Intel,
            b"AuthenticAMD" if (0x17..=0x1A).contains(&family) => Vendor::AmdZen,
            _ => Vendor::Other,
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    Vendor::Other
}

// ---------- przeliczenia (czyste funkcje, testowane) ----------

/// Intel: temperatura pakietu = TjMax − odczyt cyfrowy.
pub fn intel_temp(therm_status: u64, temp_target: u64) -> f64 {
    let tjmax = ((temp_target >> 16) & 0xFF) as f64;
    let tjmax = if tjmax == 0.0 { 100.0 } else { tjmax };
    tjmax - ((therm_status >> 16) & 0x7F) as f64
}

/// AMD Zen: Tctl z rejestru THM_TCON_CUR_TMP (bit 19 = zakres przesunięty o −49 °C).
pub fn amd_temp(smn: u64) -> f64 {
    let t = ((smn >> 21) & 0x7FF) as f64 / 8.0;
    if smn & (1 << 19) != 0 { t - 49.0 } else { t }
}

/// Jednostka energii RAPL w dżulach (bity 12:8 rejestru jednostek, Intel i AMD tak samo).
pub fn energy_unit(power_unit: u64) -> f64 {
    1.0 / (1u64 << ((power_unit >> 8) & 0x1F)) as f64
}

/// Moc z dwóch odczytów 32-bitowego licznika energii (licznik się przekręca).
pub fn power_watts(prev: u32, now: u32, unit_j: f64, seconds: f64) -> Option<f64> {
    if seconds <= 0.0 {
        return None;
    }
    let delta = now.wrapping_sub(prev) as f64 * unit_j;
    let w = delta / seconds;
    (0.0..2000.0).contains(&w).then_some(w)
}

// ---------- sterownik ----------

#[cfg(windows)]
mod driver {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows_sys::Win32::System::IO::DeviceIoControl;

    const DEVICE_TYPE: u32 = 41394;
    const fn ctl_code(function: u32) -> u32 {
        (DEVICE_TYPE << 16) | (function << 2) // METHOD_BUFFERED, FILE_ANY_ACCESS
    }
    const IOCTL_LOAD_BINARY: u32 = ctl_code(0x821);
    const IOCTL_EXECUTE_FN: u32 = ctl_code(0x841);

    /// Uchwyt do PawnIO z jednym wczytanym modułem.
    pub struct Module(HANDLE);

    unsafe impl Send for Module {}

    impl Module {
        pub fn open(blob: &[u8]) -> Result<Module, String> {
            let mut last = 0;
            for path in [r"\\?\GLOBALROOT\Device\PawnIO", r"\\.\PawnIO"] {
                let w: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
                let h = unsafe {
                    CreateFileW(w.as_ptr(), GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                                std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut())
                };
                if h != INVALID_HANDLE_VALUE {
                    let m = Module(h);
                    m.ioctl(IOCTL_LOAD_BINARY, blob, &mut [])
                        .map_err(|e| format!("PawnIO nie przyjął modułu (błąd {e}) — zaktualizuj PawnIO"))?;
                    return Ok(m);
                }
                last = unsafe { GetLastError() };
            }
            Err(match last {
                5 => "brak dostępu do PawnIO — potrzebne uprawnienia administratora".into(),
                2 | 3 => "sterownik PawnIO nie jest zainstalowany".into(),
                e => format!("nie można otworzyć PawnIO (błąd {e})"),
            })
        }

        fn ioctl(&self, code: u32, input: &[u8], output: &mut [u8]) -> Result<usize, u32> {
            let mut ret = 0u32;
            let ok = unsafe {
                DeviceIoControl(self.0, code, input.as_ptr().cast(), input.len() as u32, output.as_mut_ptr().cast(),
                                output.len() as u32, &mut ret, std::ptr::null_mut())
            };
            if ok != 0 { Ok(ret as usize) } else { Err(unsafe { GetLastError() }) }
        }

        /// Wywołuje funkcję modułu: 32 bajty nazwy, potem argumenty u64; wynik to tablica u64.
        pub fn execute(&self, name: &str, args: &[u64], out_len: usize) -> Result<Vec<u64>, String> {
            let mut input = vec![0u8; 32];
            input[..name.len().min(31)].copy_from_slice(&name.as_bytes()[..name.len().min(31)]);
            for a in args {
                input.extend_from_slice(&a.to_le_bytes());
            }
            let mut out = vec![0u8; out_len * 8];
            let n = self.ioctl(IOCTL_EXECUTE_FN, &input, &mut out).map_err(|e| format!("{name}: błąd {e}"))?;
            Ok(out[..n.min(out.len())].as_chunks::<8>().0.iter().map(|c| u64::from_le_bytes(*c)).collect())
        }

        pub fn read(&self, name: &str, arg: u64) -> Result<u64, String> {
            self.execute(name, &[arg], 1)?.first().copied().ok_or_else(|| format!("{name}: brak wyniku"))
        }
    }

    impl Drop for Module {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    /// Muteks wspólny z innymi programami do odczytów PCI/SMN (LHM, HWiNFO itd.).
    pub struct PciLock(HANDLE);

    impl PciLock {
        pub fn acquire() -> Option<PciLock> {
            use windows_sys::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
            let name: Vec<u16> = "Global\\Access_PCI".encode_utf16().chain(Some(0)).collect();
            let h = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
            if h.is_null() {
                return None;
            }
            match unsafe { WaitForSingleObject(h, 200) } {
                0 | 0x80 => Some(PciLock(h)), // WAIT_OBJECT_0 / WAIT_ABANDONED
                _ => {
                    unsafe { CloseHandle(h) };
                    None
                }
            }
        }
    }

    impl Drop for PciLock {
        fn drop(&mut self) {
            use windows_sys::Win32::System::Threading::ReleaseMutex;
            unsafe {
                ReleaseMutex(self.0);
                CloseHandle(self.0);
            }
        }
    }
}

#[cfg(windows)]
pub use driver::Module;

/// Czy sterownik PawnIO jest zainstalowany (wpis usługi — czytelny bez uprawnień).
pub fn is_installed() -> bool {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        winreg::RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SYSTEM\CurrentControlSet\Services\PawnIO").is_ok()
    }
    #[cfg(not(windows))]
    false
}

/// Czytnik temperatury i mocy pakietu CPU.
#[cfg(windows)]
pub struct CpuSensor {
    vendor: Vendor,
    module: Module,
    unit_j: f64,
    tjmax_reg: u64,
    last_energy: Option<(u32, Instant)>,
}

#[cfg(windows)]
impl CpuSensor {
    pub fn open() -> Result<CpuSensor, String> {
        let vendor = cpu_vendor();
        let blob = match vendor {
            Vendor::Intel => INTEL_MSR,
            Vendor::AmdZen => AMD_FAMILY17,
            Vendor::Other => return Err("ten procesor nie jest obsługiwany (tylko Intel i AMD Ryzen)".into()),
        };
        let module = Module::open(blob)?;
        let (unit_reg, tjmax_reg) = match vendor {
            Vendor::Intel => (
                module.read("ioctl_read_msr", MSR_RAPL_POWER_UNIT)?,
                module.read("ioctl_read_msr", MSR_IA32_TEMPERATURE_TARGET).unwrap_or(0),
            ),
            _ => (module.read("ioctl_read_msr", AMD_MSR_PWR_UNIT)?, 0),
        };
        Ok(CpuSensor { vendor, module, unit_j: energy_unit(unit_reg), tjmax_reg, last_energy: None })
    }

    pub fn vendor(&self) -> Vendor {
        self.vendor
    }

    pub fn temperature(&self) -> Result<f64, String> {
        match self.vendor {
            Vendor::Intel => Ok(intel_temp(self.module.read("ioctl_read_msr", MSR_IA32_PACKAGE_THERM_STATUS)?, self.tjmax_reg)),
            _ => {
                let _lock = driver::PciLock::acquire();
                Ok(amd_temp(self.module.read("ioctl_read_smn", AMD_SMN_THM_TCON_CUR_TMP)?))
            }
        }
    }

    /// Moc pakietu [W]; pierwszy odczyt tylko zapamiętuje licznik (zwraca None).
    pub fn power(&mut self) -> Result<Option<f64>, String> {
        let msr = if self.vendor == Vendor::Intel { MSR_PKG_ENERGY_STATUS } else { AMD_MSR_PKG_ENERGY_STAT };
        let now = (self.module.read("ioctl_read_msr", msr)? & 0xFFFF_FFFF) as u32;
        let t = Instant::now();
        let w = self
            .last_energy
            .and_then(|(prev, pt)| power_watts(prev, now, self.unit_j, t.duration_since(pt).as_secs_f64()));
        self.last_energy = Some((now, t));
        Ok(w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intel_math() {
        // TjMax 100 °C (0x64 w bitach 23:16), odczyt 38 → 62 °C
        assert_eq!(intel_temp(38 << 16, 0x64 << 16), 62.0);
        assert_eq!(intel_temp((38 << 16) | 0x8800_0000, 0x0069_0000), 67.0); // TjMax 105, bity stanu ignorowane
        assert_eq!(intel_temp(10 << 16, 0), 90.0); // brak TjMax → 100
    }

    #[test]
    fn amd_math() {
        assert_eq!(amd_temp(((54.5 * 8.0) as u64) << 21), 54.5);
        assert_eq!(amd_temp((((54.5 + 49.0) * 8.0) as u64) << 21 | (1 << 19)), 54.5);
    }

    #[test]
    fn rapl_math() {
        let unit = energy_unit(0x000A_0E03); // ESU = 14 → 1/16384 J
        assert_eq!(unit, 1.0 / 16384.0);
        assert_eq!(power_watts(0, 16384 * 65, unit, 1.0), Some(65.0));
        // przekręcenie licznika
        assert_eq!(power_watts(u32::MAX - 16383, 16384 * 10, unit, 0.5), Some(22.0));
        assert_eq!(power_watts(0, 1, unit, 0.0), None);
        assert_eq!(power_watts(0, u32::MAX, unit, 0.001), None); // nierealna wartość odrzucona
    }

    #[test]
    fn modules_embedded() {
        assert_eq!(INTEL_MSR.len(), 5452);
        assert_eq!(AMD_FAMILY17.len(), 10652);
        assert_ne!(cpu_vendor(), Vendor::Other, "na tym komputerze oczekiwano Intela lub Ryzena");
    }

    #[test]
    fn open_without_admin_fails_cleanly() {
        // bez sterownika / bez uprawnień — czytelny błąd, nie panika
        if let Err(e) = CpuSensor::open() {
            assert!(!e.is_empty());
        }
    }
}
