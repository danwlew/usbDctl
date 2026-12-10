//! Pakiety ekranu DeepCool CH270 DIGITAL (protokół „CH Series 2nd Generation”).
//!
//! Układ 64-bajtowego raportu HID według mapy z projektu deepcool-digital-linux
//! (device-list/tables/ch-series-gen2.md, GPL-3.0) — tu napisany od nowa:
//!
//! | bajty   | znaczenie                                  |
//! |---------|--------------------------------------------|
//! | D0      | 16 — numer raportu HID                      |
//! | D1..D5  | 104, 1, 6, 35, 1 — stały nagłówek           |
//! | D6      | tryb ekranu ([`Mode`])                      |
//! | D7-D8   | moc CPU [W], U16 big-endian                 |
//! | D9      | jednostka: 0 = °C, 1 = °F                   |
//! | D10-D13 | temp. CPU, F32 big-endian                   |
//! | D14     | użycie CPU [%]                              |
//! | D15-D16 | zegar CPU [MHz], U16                        |
//! | D17-D18 | wentylator CPU [RPM], U16                   |
//! | D19-D20 | moc GPU [W], U16                            |
//! | D21-D24 | temp. GPU, F32                              |
//! | D25     | użycie GPU [%]                              |
//! | D26-D27 | zegar GPU [MHz], U16                        |
//! | D28-D29 | moc PSU [W], U16                            |
//! | D30-D33 | temp. PSU, F32                              |
//! | D34     | użycie PSU [%]                              |
//! | D35-D36 | druga moc PSU (tryb 6), U16 — zera          |
//! | D37-D38 | wentylator PSU [RPM], U16                   |
//!
//! Sekcja PSU (tryb 5) pokazuje dane gry; co trafia w które pole, wybiera użytkownik
//! (`[deepcool.game]`), puste pole = zera.
//! | D40     | suma D1..D39 mod 256                        |
//! | D41     | 22 — bajt kończący                          |

pub const VENDOR_ID: u16 = 0x3633;
pub const PRODUCTS: &[(u16, &str)] = &[
    (0x0016, "CH270 DIGITAL"),
    (0x0013, "CH170 DIGITAL"),
    (0x001B, "CH690 DIGITAL"),
];
pub const PACKET_LEN: usize = 64;
const HEADER: [u8; 6] = [16, 104, 1, 6, 35, 1];
const TERMINATOR: u8 = 22;

pub fn product_name(pid: u16) -> Option<&'static str> {
    PRODUCTS.iter().find(|(p, _)| *p == pid).map(|(_, n)| *n)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// test wyświetlacza (wszystkie segmenty)
    Test = 1,
    /// CPU: temp, moc, użycie, zegar
    Cpu = 2,
    /// CPU: temp, moc, użycie, obroty wentylatora
    CpuFan = 3,
    /// GPU: temp, moc, użycie, zegar
    Gpu = 4,
    /// Sekcja PSU (tryb 5: temp, moc, użycie, wentylator) z danymi gry ([`Readings::psu`])
    Fps = 5,
    /// Użycie CPU na pierwszym planie (ekrany jednej liczby; CH gen2: jak `Cpu`)
    CpuUsage = 12,
    /// Użycie GPU na pierwszym planie (CH gen2: jak `Gpu`)
    GpuUsage = 14,
    /// Moc CPU na pierwszym planie (LS, LP; CH gen2: jak `Cpu`)
    CpuPower = 22,
}

impl Mode {
    pub fn parse(s: &str) -> Result<Mode, String> {
        match s.trim().to_lowercase().replace('-', "_").as_str() {
            "cpu" | "cpu_freq" => Ok(Mode::Cpu),
            "cpu_fan" => Ok(Mode::CpuFan),
            "gpu" => Ok(Mode::Gpu),
            "test" => Ok(Mode::Test),
            "fps" | "game" => Ok(Mode::Fps),
            "cpu_usage" => Ok(Mode::CpuUsage),
            "gpu_usage" => Ok(Mode::GpuUsage),
            "cpu_power" => Ok(Mode::CpuPower),
            _ => Err(format!(
                "unknown mode {s:?}; allowed: cpu, cpu_fan, cpu_usage, cpu_power, gpu, gpu_usage, fps, test"
            )),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mode::Test => "test",
            Mode::Cpu => "cpu",
            Mode::CpuFan => "cpu_fan",
            Mode::Gpu => "gpu",
            Mode::Fps => "fps",
            Mode::CpuUsage => "cpu_usage",
            Mode::GpuUsage => "gpu_usage",
            Mode::CpuPower => "cpu_power",
        }
    }

    /// Bajt trybu D6 ekranów CH gen2.
    pub fn gen2_code(self) -> u8 {
        match self {
            Mode::CpuUsage | Mode::CpuPower => Mode::Cpu as u8,
            Mode::GpuUsage => Mode::Gpu as u8,
            m => m as u8,
        }
    }
}

impl TryFrom<String> for Mode {
    type Error = String;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        Mode::parse(&s)
    }
}

/// Odczyty w jednostkach podstawowych (°C, W, %, MHz, RPM). `None` = brak.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Readings {
    pub cpu_temp: Option<f64>,
    pub cpu_power: Option<f64>,
    pub cpu_usage: Option<f64>,
    pub cpu_freq: Option<f64>,
    pub cpu_fan: Option<f64>,
    pub gpu_temp: Option<f64>,
    pub gpu_power: Option<f64>,
    pub gpu_usage: Option<f64>,
    pub gpu_freq: Option<f64>,
    /// Gra (PresentMon): klatki/s — krok gry pokazuje się tylko, gdy jest.
    pub fps: Option<f64>,
    /// Wartości pól sekcji PSU w trybie gry.
    pub psu: Psu,
    /// Sekcja PSU poza krokiem gry: tylko pola ustawione na zegar.
    pub psu_idle: Psu,
    /// Wszystkie karty (dla kroków z wybraną kartą).
    pub gpus: Vec<GpuReadings>,
}

/// Odczyty jednej karty graficznej.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuReadings {
    pub name: String,
    pub temp: Option<f64>,
    pub power: Option<f64>,
    pub usage: Option<f64>,
    pub freq: Option<f64>,
}

impl Readings {
    /// Karta, której nazwa zawiera `name` (bez rozróżniania wielkości liter); pusta = wybrana.
    pub fn gpu(&self, name: &str) -> Option<&GpuReadings> {
        let n = name.to_lowercase();
        (!n.is_empty()).then(|| self.gpus.iter().find(|g| g.name.to_lowercase().contains(&n))).flatten()
    }

    /// Te odczyty z kartą `name` w polach GPU (pusta nazwa albo brak karty = bez zmian).
    pub fn with_gpu(&self, name: &str) -> Readings {
        let mut r = self.clone();
        if let Some(g) = self.gpu(name) {
            (r.gpu_temp, r.gpu_power, r.gpu_usage, r.gpu_freq) = (g.temp, g.power, g.usage, g.freq);
        }
        r
    }
}

/// Pola sekcji PSU; `None` = puste pole (zera).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Psu {
    pub temp: Option<f64>,
    pub power: Option<f64>,
    pub usage: Option<f64>,
    pub fan: Option<f64>,
}

fn u16be(v: Option<f64>) -> [u8; 2] {
    (v.unwrap_or(0.0).round().clamp(0.0, 65535.0) as u16).to_be_bytes()
}

fn pct(v: Option<f64>) -> u8 {
    v.unwrap_or(0.0).round().clamp(0.0, 100.0) as u8
}

fn temp(v: Option<f64>, fahrenheit: bool) -> [u8; 4] {
    let t = match v {
        Some(c) if fahrenheit => c * 9.0 / 5.0 + 32.0,
        Some(c) => c,
        None => 0.0,
    };
    (t as f32).to_be_bytes()
}

pub fn build_packet(mode: Mode, r: &Readings, fahrenheit: bool) -> [u8; PACKET_LEN] {
    let mut d = [0u8; PACKET_LEN];
    d[..6].copy_from_slice(&HEADER);
    d[6] = mode.gen2_code();
    let mode = match mode {
        Mode::CpuUsage | Mode::CpuPower => Mode::Cpu,
        Mode::GpuUsage => Mode::Gpu,
        m => m,
    };
    d[9] = fahrenheit as u8;
    if mode != Mode::Test {
        d[7..9].copy_from_slice(&u16be(r.cpu_power));
        d[10..14].copy_from_slice(&temp(r.cpu_temp, fahrenheit));
        d[14] = pct(r.cpu_usage);
        if mode == Mode::Cpu {
            d[15..17].copy_from_slice(&u16be(r.cpu_freq));
        }
        if mode == Mode::CpuFan {
            d[17..19].copy_from_slice(&u16be(r.cpu_fan));
        }
        d[19..21].copy_from_slice(&u16be(r.gpu_power));
        d[21..25].copy_from_slice(&temp(r.gpu_temp, fahrenheit));
        d[25] = pct(r.gpu_usage);
        d[26..28].copy_from_slice(&u16be(r.gpu_freq));
    }
    // Sekcja PSU: dane gry w kroku gry; na innych krokach tylko pola z zegarem (puste pola = zera).
    if mode != Mode::Test {
        let p = if mode == Mode::Fps { &r.psu } else { &r.psu_idle };
        // pole temperatury niesie zwykłą liczbę (FPS, ms), więc bez przeliczania na °F
        d[28..30].copy_from_slice(&u16be(p.power));
        d[30..34].copy_from_slice(&(p.temp.unwrap_or(0.0) as f32).to_be_bytes());
        d[34] = pct(p.usage);
        d[37..39].copy_from_slice(&u16be(p.fan));
    }
    d[40] = (d[1..40].iter().map(|&b| b as u32).sum::<u32>() % 256) as u8;
    d[41] = TERMINATOR;
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    fn be16(b: &[u8]) -> u16 {
        u16::from_be_bytes([b[0], b[1]])
    }
    fn bef32(b: &[u8]) -> f32 {
        f32::from_be_bytes([b[0], b[1], b[2], b[3]])
    }

    #[test]
    fn layout() {
        let r = Readings {
            cpu_temp: Some(55.5), cpu_power: Some(88.0), cpu_usage: Some(42.0),
            cpu_freq: Some(4850.0), gpu_temp: Some(61.0), gpu_power: Some(210.0),
            gpu_usage: Some(97.0), gpu_freq: Some(2610.0), ..Default::default()
        };
        let p = build_packet(Mode::Cpu, &r, false);
        assert_eq!(p[..7], [16, 104, 1, 6, 35, 1, 2]);
        assert_eq!(be16(&p[7..9]), 88);
        assert_eq!(p[9], 0);
        assert_eq!(bef32(&p[10..14]), 55.5);
        assert_eq!(p[14], 42);
        assert_eq!(be16(&p[15..17]), 4850);
        assert_eq!(be16(&p[19..21]), 210);
        assert_eq!(bef32(&p[21..25]), 61.0);
        assert_eq!(p[25], 97);
        assert_eq!(be16(&p[26..28]), 2610);
        assert_eq!(p[40] as u32, p[1..40].iter().map(|&b| b as u32).sum::<u32>() % 256);
        assert_eq!(p[41], 22);
        assert!(p[42..].iter().all(|&b| b == 0));
    }

    #[test]
    fn fahrenheit_and_clamping() {
        let r = Readings { cpu_temp: Some(100.0), cpu_usage: Some(150.0), gpu_power: Some(-5.0),
                           cpu_freq: Some(4000.0), ..Default::default() };
        let p = build_packet(Mode::Gpu, &r, true);
        assert_eq!(p[9], 1);
        assert_eq!(bef32(&p[10..14]), 212.0);
        assert_eq!(p[14], 100);
        assert_eq!(p[19..21], [0, 0]);
        assert_eq!(p[15..17], [0, 0], "zegar CPU tylko w trybie cpu");
    }

    #[test]
    fn missing_values_are_zero() {
        let p = build_packet(Mode::Cpu, &Readings::default(), false);
        assert!(p[7..40].iter().all(|&b| b == 0));
    }

    #[test]
    fn fps_in_psu_section() {
        let psu = Psu { power: Some(143.6), temp: Some(98.0), usage: Some(6.4), fan: Some(6.96) };
        let r = Readings { fps: Some(143.6), psu, cpu_temp: Some(55.0), ..Default::default() };
        let p = build_packet(Mode::Fps, &r, true);
        assert_eq!(p[6], 5);
        assert_eq!(be16(&p[28..30]), 144);
        assert_eq!(bef32(&p[30..34]), 98.0, "bez przeliczania na °F");
        assert_eq!(p[34], 6);
        assert_eq!(p[35..37], [0, 0]);
        assert_eq!(be16(&p[37..39]), 7);
        assert_eq!(bef32(&p[10..14]), 131.0, "CPU nadal wypełnione (w °F)");
        assert_eq!(p[40] as u32, p[1..40].iter().map(|&b| b as u32).sum::<u32>() % 256);
        // inne tryby zostawiają sekcję PSU pustą
        assert!(build_packet(Mode::Gpu, &r, false)[28..40].iter().all(|&b| b == 0));
        // zegar w polu wentylatora PSU także na innych krokach
        let clock = Readings { psu_idle: Psu { fan: Some(2134.0), ..Default::default() }, ..r.clone() };
        let g = build_packet(Mode::Gpu, &clock, false);
        assert_eq!(be16(&g[37..39]), 2134);
        assert!(g[28..37].iter().all(|&b| b == 0));
        // puste pola = zera
        let empty = Readings { fps: Some(60.0), ..Default::default() };
        assert!(build_packet(Mode::Fps, &empty, false)[28..40].iter().all(|&b| b == 0));
    }

    #[test]
    fn parse_modes() {
        assert_eq!(Mode::parse("CPU-Fan").unwrap(), Mode::CpuFan);
        assert!(Mode::parse("psu").is_err());
        assert_eq!(Mode::parse("FPS").unwrap(), Mode::Fps);
    }
}
