//! Other DeepCool DIGITAL displays — **beta**: written from public protocol
//! descriptions (the deepcool-digital-linux device tables and code, GPL-3.0;
//! re-implemented here), not tested on hardware by us.
//!
//! Every family takes a 64-byte HID report (report ID 16) rewritten every
//! interval, except the CH510 which takes an ASCII line. The rotation's modes
//! are mapped onto what each display can show:
//!
//! | family | shows | `fps` step |
//! |---|---|---|
//! | AK / LS / AG | one 3-digit (AG: 2-digit) value, °C/°F or % symbol, usage bar | game "W" field with the % symbol |
//! | CH gen1 (CH360/CH560/CH650/MORPHEUS) | two values: CPU on top, GPU below | game "W" and "°C" fields |
//! | LD / AK PRO / LQ / NYX / ASSASSIN IV VC | W, °C, %, (MHz); the device cycles its own pages | game W, °C, %, RPM→MHz fields |
//! | LP (14×14 dot matrix) | two values with units | game "W" and "°C" fields |
//! | CH510 MESH | usage bar and a 3-digit temperature | GPU usage and the game "W" field |

use super::protocol::{Mode, Readings};

pub const VID: u16 = 0x3633;
pub const VID_CH510: u16 = 0x34D3;
pub const REPORT_ID: u8 = 16;
pub const LEN: usize = 64;
const TERMINATOR: u8 = 22;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// CH170 / CH270 / CH690 DIGITAL — tested ([`super::protocol::build_packet`]).
    ChGen2,
    /// AK400 / AK500 / AK500S / AK620 DIGITAL (+ SE).
    Ak,
    /// LS520 SE / LS720 SE DIGITAL: like AK, the % symbol means watts.
    Ls,
    /// AG300 / AG400 / AG500 / AG620 DIGITAL: two digits.
    Ag,
    /// CH360 / CH560 / CH650 DIGITAL, MORPHEUS: CPU and GPU blocks.
    ChGen1,
    /// LD240 / LD360.
    Ld,
    /// AK400 DIGITAL PRO.
    Ak400Pro,
    /// AK500 / AK620 DIGITAL PRO.
    AkPro,
    /// LQ240 / LQ360, ASSASSIN IV VC VISION, AK G2 / AK700 DIGITAL NYX.
    Lq,
    /// LP240 / LP360: 14×14 dot matrix.
    Lp,
    /// CH510 MESH DIGITAL: ASCII line.
    Ch510,
}

impl Family {
    pub fn beta(self) -> bool {
        self != Family::ChGen2
    }
}

pub struct Model {
    pub vid: u16,
    pub pid: u16,
    pub name: &'static str,
    pub family: Family,
}

const fn m(pid: u16, name: &'static str, family: Family) -> Model {
    Model { vid: VID, pid, name, family }
}

pub const MODELS: &[Model] = &[
    m(0x0016, "CH270 DIGITAL", Family::ChGen2),
    m(0x0013, "CH170 DIGITAL", Family::ChGen2),
    m(0x001B, "CH690 DIGITAL", Family::ChGen2),
    m(0x0001, "AK400 DIGITAL", Family::Ak),
    m(0x0002, "AK620 DIGITAL", Family::Ak),
    m(0x0003, "AK500 DIGITAL", Family::Ak),
    m(0x0004, "AK500S DIGITAL", Family::Ak),
    m(0x0006, "LS520 SE / LS720 SE DIGITAL", Family::Ls),
    m(0x0008, "AG400 / AG620 DIGITAL", Family::Ag),
    m(0x0005, "CH560 / CH650 DIGITAL", Family::ChGen1),
    m(0x0007, "MORPHEUS", Family::ChGen1),
    m(0x0015, "CH360 DIGITAL", Family::ChGen1),
    m(0x000A, "LD240 / LD360", Family::Ld),
    m(0x0010, "AK400 DIGITAL PRO", Family::Ak400Pro),
    m(0x0011, "AK500 DIGITAL PRO", Family::AkPro),
    m(0x0012, "AK620 DIGITAL PRO", Family::AkPro),
    m(0x000D, "LQ240 / LQ360", Family::Lq),
    m(0x000F, "ASSASSIN IV VC VISION", Family::Lq),
    m(0x001F, "ASSASSIN IV VC VISION", Family::Lq),
    m(0x0029, "AK620 G2 DIGITAL NYX", Family::Lq),
    m(0x002A, "AK700 DIGITAL NYX", Family::Lq),
    m(0x002B, "AK400 G2 DIGITAL NYX", Family::Lq),
    m(0x002C, "AK500 G2 DIGITAL NYX", Family::Lq),
    m(0x000C, "LP240 / LP360", Family::Lp),
    Model { vid: VID_CH510, pid: 0x1100, name: "CH510 MESH DIGITAL", family: Family::Ch510 },
];

pub fn model(vid: u16, pid: u16) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.vid == vid && m.pid == pid)
}

/// Settings that shape the packets.
#[derive(Clone, Copy, Debug, Default)]
pub struct Opts {
    pub fahrenheit: bool,
    /// Alarm flag (AK / LS / AG) at CPU ≥ 90 °C.
    pub alarm: bool,
}

/// Packets to send once after opening.
pub fn init_packets(f: Family) -> Vec<Vec<u8>> {
    let pkt = |bytes: &[u8]| {
        let mut d = vec![0u8; LEN];
        d[0] = REPORT_ID;
        d[1..1 + bytes.len()].copy_from_slice(bytes);
        d
    };
    match f {
        Family::Ak | Family::Ls | Family::ChGen1 => vec![pkt(&[170])],
        Family::Ld => vec![pkt(&[104, 1, 1, 2, 3, 1, 112, 22]), pkt(&[104, 1, 1, 2, 2, 0, 110, 22])],
        _ => vec![],
    }
}

fn conv(c: Option<f64>, fahrenheit: bool) -> Option<f64> {
    c.map(|c| if fahrenheit { c * 9.0 / 5.0 + 32.0 } else { c })
}

fn int(v: Option<f64>, max: f64) -> u32 {
    v.filter(|v| v.is_finite()).unwrap_or(0.0).round().clamp(0.0, max) as u32
}

fn digits3(v: Option<f64>) -> [u8; 3] {
    let n = int(v, 999.0);
    [(n / 100) as u8, (n / 10 % 10) as u8, (n % 10) as u8]
}

/// Usage bar 1..10.
fn bar(usage: Option<f64>) -> u8 {
    let u = usage.unwrap_or(0.0).clamp(0.0, 100.0);
    if u < 15.0 { 1 } else { (u / 10.0).round() as u8 }
}

fn checksum(d: &mut [u8], end: usize) {
    d[end + 1] = (d[1..=end].iter().map(|&b| b as u32).sum::<u32>() % 256) as u8;
    d[end + 2] = TERMINATOR;
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Sym {
    Temp,
    Usage,
}

fn sym_byte(s: Sym, fahrenheit: bool) -> u8 {
    match (s, fahrenheit) {
        (Sym::Temp, false) => 19,
        (Sym::Temp, true) => 35,
        (Sym::Usage, _) => 76,
    }
}

fn is_gpu(mode: Mode) -> bool {
    matches!(mode, Mode::Gpu | Mode::GpuUsage | Mode::Fps)
}

/// One value with its symbol, for the single-value families.
fn single(f: Family, mode: Mode, r: &Readings, o: Opts) -> (Option<f64>, Sym) {
    let ct = conv(r.cpu_temp, o.fahrenheit);
    let gt = conv(r.gpu_temp, o.fahrenheit);
    match (mode, f) {
        (Mode::Test, _) => (Some(888.0), Sym::Temp),
        (Mode::Fps, _) => (r.psu.power, Sym::Usage),
        (Mode::CpuUsage | Mode::CpuPower, Family::Ls) => (r.cpu_power, Sym::Usage),
        (Mode::CpuUsage, _) => (r.cpu_usage, Sym::Usage),
        (Mode::GpuUsage, Family::Ls) => (gt, Sym::Temp),
        (Mode::GpuUsage, _) => (r.gpu_usage, Sym::Usage),
        (Mode::Gpu, _) => (gt, Sym::Temp),
        (Mode::Cpu | Mode::CpuFan | Mode::CpuPower, _) => (ct, Sym::Temp),
    }
}

/// The packet (or ASCII line) for one interval.
pub fn build(f: Family, mode: Mode, r: &Readings, o: Opts) -> Vec<u8> {
    let mut d = vec![0u8; LEN];
    d[0] = REPORT_ID;
    let test = mode == Mode::Test;
    let usage = if is_gpu(mode) { r.gpu_usage } else { r.cpu_usage };
    let alarm = o.alarm && r.cpu_temp.is_some_and(|t| t >= 90.0);
    match f {
        Family::ChGen2 => return super::protocol::build_packet(mode, r, o.fahrenheit).to_vec(),
        Family::Ak | Family::Ls => {
            let (v, s) = single(f, mode, r, o);
            d[1] = sym_byte(s, o.fahrenheit && s == Sym::Temp);
            d[2] = if test { 10 } else { bar(usage) };
            d[3..6].copy_from_slice(&digits3(v));
            d[6] = alarm as u8;
        }
        Family::Ag => {
            // No °F on the AG series.
            let (v, s) = single(f, mode, r, Opts { fahrenheit: false, ..o });
            let n = int(v, 99.0);
            d[1] = sym_byte(s, false);
            d[3] = (n / 10) as u8;
            d[4] = (n % 10) as u8;
            d[5] = alarm as u8;
        }
        Family::ChGen1 => {
            let (top, bottom, s) = match mode {
                Mode::Test => (Some(888.0), Some(888.0), Sym::Temp),
                Mode::Fps => (r.psu.power, r.psu.temp, Sym::Usage),
                Mode::CpuUsage | Mode::GpuUsage => (r.cpu_usage, r.gpu_usage, Sym::Usage),
                _ => (conv(r.cpu_temp, o.fahrenheit), conv(r.gpu_temp, o.fahrenheit), Sym::Temp),
            };
            let sb = sym_byte(s, o.fahrenheit && s == Sym::Temp);
            d[1] = sb;
            d[2] = if test { 10 } else { bar(r.cpu_usage) };
            d[3..6].copy_from_slice(&digits3(top));
            d[6] = sb;
            d[7] = if test { 10 } else { bar(r.gpu_usage) };
            d[8..11].copy_from_slice(&digits3(bottom));
        }
        Family::Ld | Family::Ak400Pro | Family::AkPro | Family::Lq => {
            // (power W, temperature, usage %, clock MHz); temperature converted unless raw
            let (p, t, u, mhz) = match mode {
                Mode::Test => (Some(888.0), Some(88.0), Some(88.0), Some(8888.0)),
                Mode::Fps => (r.psu.power, r.psu.temp, r.psu.usage, r.psu.fan),
                Mode::Gpu | Mode::GpuUsage => (r.gpu_power, conv(r.gpu_temp, o.fahrenheit), r.gpu_usage, r.gpu_freq),
                _ => (r.cpu_power, conv(r.cpu_temp, o.fahrenheit), r.cpu_usage, r.cpu_freq),
            };
            let power = (int(p, 65535.0) as u16).to_be_bytes();
            let temp = (int(t, 999.0) as f32).to_be_bytes();
            let usage = int(u, 100.0) as u8;
            let freq = (int(mhz, 65535.0) as u16).to_be_bytes();
            let at = match f {
                Family::Lq => {
                    d[1..7].copy_from_slice(&[104, 1, 8, 12, 1, 2]);
                    7
                }
                Family::AkPro => {
                    d[1..8].copy_from_slice(&[104, 1, 4, 13, 1, 2, 8]);
                    8
                }
                _ => {
                    let class = if f == Family::Ld { 1 } else { 2 };
                    d[1..8].copy_from_slice(&[104, 1, class, 11, 1, 2, 5]);
                    8
                }
            };
            d[at..at + 2].copy_from_slice(&power);
            d[at + 2] = o.fahrenheit as u8;
            d[at + 3..at + 7].copy_from_slice(&temp);
            d[at + 7] = usage;
            let end = if matches!(f, Family::AkPro | Family::Lq) {
                d[at + 8..at + 10].copy_from_slice(&freq);
                at + 9
            } else {
                at + 7
            };
            checksum(&mut d, end);
        }
        Family::Lp => {
            let deg = if o.fahrenheit { Unit::Fahrenheit } else { Unit::Celsius };
            let ct = conv(r.cpu_temp, o.fahrenheit);
            let gt = conv(r.gpu_temp, o.fahrenheit);
            let rows = match mode {
                Mode::Test => None,
                Mode::Fps => Some([(r.psu.power, Unit::Empty), (r.psu.temp, Unit::Empty)]),
                Mode::CpuUsage => Some([(r.cpu_usage, Unit::Percent), (ct, deg)]),
                Mode::CpuPower => Some([(r.cpu_power, Unit::Watt), (ct, deg)]),
                Mode::Gpu => Some([(gt, deg), (r.gpu_usage, Unit::Percent)]),
                Mode::GpuUsage => Some([(r.gpu_usage, Unit::Percent), (gt, deg)]),
                Mode::Cpu | Mode::CpuFan => Some([(ct, deg), (r.cpu_usage, Unit::Percent)]),
            };
            let mut px = [[rows.is_none(); 14]; 14];
            if let Some([a, b]) = rows {
                draw_value(&mut px, 1, int(a.0, 999.0), a.1);
                draw_value(&mut px, 8, int(b.0, 999.0), b.1);
            }
            d[1..6].copy_from_slice(&[104, 1, 5, 29, 1]);
            d[6..34].copy_from_slice(&matrix_bytes(&px));
            checksum(&mut d, 33);
        }
        Family::Ch510 => {
            let (u, t) = match mode {
                Mode::Test => (Some(100.0), Some(888.0)),
                Mode::Fps => (r.gpu_usage, r.psu.power),
                m if is_gpu(m) => (r.gpu_usage, conv(r.gpu_temp, o.fahrenheit)),
                _ => (r.cpu_usage, conv(r.cpu_temp, o.fahrenheit)),
            };
            let unit = if o.fahrenheit { "F" } else { "C" };
            return format!("HLXDATA({},{},0,0,{unit})\r\n", int(u, 100.0), int(t, 999.0)).into_bytes();
        }
    }
    d
}

// --- LP dot matrix -------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Unit {
    Empty,
    Percent,
    Celsius,
    Fahrenheit,
    Watt,
}

/// 3×5 digits, rows top to bottom, bit 2 = left column.
const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b010, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];

/// 5×5 units, bit 4 = left column.
fn unit_glyph(u: Unit) -> [u8; 5] {
    match u {
        Unit::Empty => [0; 5],
        Unit::Percent => [0b11001, 0b11010, 0b00100, 0b01011, 0b10011],
        Unit::Celsius => [0b10000, 0b00110, 0b01000, 0b01000, 0b00110],
        Unit::Fahrenheit => [0b10110, 0b00100, 0b00110, 0b00100, 0b00100],
        Unit::Watt => [0b00000, 0b10101, 0b10101, 0b10101, 0b01010],
    }
}

fn put(px: &mut [[bool; 14]; 14], rows: &[u8], width: u32, row: usize, col: usize) {
    for (dy, bits) in rows.iter().enumerate() {
        for dx in 0..width as usize {
            let (y, x) = (row + dy, col + dx);
            if y < 14 && x < 14 {
                px[y][x] = bits >> (width as usize - 1 - dx) & 1 == 1;
            }
        }
    }
}

/// A value (up to 3 digits) with its unit, five rows tall from `row`.
fn draw_value(px: &mut [[bool; 14]; 14], row: usize, v: u32, unit: Unit) {
    if v < 100 {
        put(px, &DIGITS[(v / 10) as usize], 3, row, 1);
        put(px, &DIGITS[(v % 10) as usize], 3, row, 5);
        put(px, &unit_glyph(unit), 5, row, 9);
    } else {
        put(px, &DIGITS[(v / 100) as usize], 3, row, 1);
        put(px, &DIGITS[(v / 10 % 10) as usize], 3, row, 5);
        put(px, &DIGITS[(v % 10) as usize], 3, row, 9);
        put(px, &unit_glyph(unit), 5, row, 13);
    }
}

/// Pixels to the 28 bitmap bytes: even rows by column, then odd rows by column reversed.
fn matrix_bytes(px: &[[bool; 14]; 14]) -> [u8; 28] {
    const BITS: [u8; 7] = [16, 32, 64, 128, 1, 2, 4];
    let mut out = [0u8; 28];
    for col in 0..14 {
        for (i, bit) in BITS.iter().enumerate() {
            if px[i * 2][col] {
                out[col] |= bit;
            }
            if px[i * 2 + 1][col] {
                out[27 - col] |= bit;
            }
        }
    }
    out
}

// --- HID report descriptor -----------------------------------------------

/// Whether a HID report descriptor declares report IDs (item tag 0x85).
pub fn has_report_ids(desc: &[u8]) -> bool {
    let mut i = 0;
    while i < desc.len() {
        let b = desc[i];
        if b == 0xFE {
            // long item: size in the next byte
            let size = desc.get(i + 1).copied().unwrap_or(0) as usize;
            i += 3 + size;
            continue;
        }
        if b & 0xFC == 0x84 {
            return true;
        }
        let size = match b & 3 {
            3 => 4,
            n => n as usize,
        };
        i += 1 + size;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r() -> Readings {
        Readings {
            cpu_temp: Some(45.0),
            cpu_power: Some(120.0),
            cpu_usage: Some(37.0),
            cpu_freq: Some(4500.0),
            gpu_temp: Some(61.0),
            gpu_power: Some(250.0),
            gpu_usage: Some(98.0),
            gpu_freq: Some(2600.0),
            fps: Some(144.0),
            psu: super::super::protocol::Psu { power: Some(144.0), temp: Some(97.0), usage: Some(80.0), fan: Some(7.0) },
            ..Default::default()
        }
    }

    #[test]
    fn models_are_unique() {
        for (i, a) in MODELS.iter().enumerate() {
            assert!(MODELS[i + 1..].iter().all(|b| (a.vid, a.pid) != (b.vid, b.pid)), "{}", a.name);
        }
        assert_eq!(model(VID, 0x0016).unwrap().family, Family::ChGen2);
        assert!(model(VID, 0x0002).unwrap().family.beta());
    }

    #[test]
    fn ak_series() {
        let o = Opts::default();
        let p = build(Family::Ak, Mode::Cpu, &r(), o);
        assert_eq!(&p[..7], &[16, 19, 4, 0, 4, 5, 0]);
        let p = build(Family::Ak, Mode::CpuUsage, &r(), o);
        assert_eq!(&p[1..6], &[76, 4, 0, 3, 7]);
        let p = build(Family::Ak, Mode::Fps, &r(), Opts { fahrenheit: true, alarm: true });
        assert_eq!(&p[1..7], &[76, 10, 1, 4, 4, 0], "FPS with the % symbol, GPU usage bar");
        let hot = Readings { cpu_temp: Some(92.0), ..r() };
        let p = build(Family::Ak, Mode::Cpu, &hot, Opts { fahrenheit: true, alarm: true });
        assert_eq!(&p[1..7], &[35, 4, 1, 9, 8, 1], "°F and the alarm");
        assert_eq!(build(Family::Ls, Mode::CpuPower, &r(), o)[1..6], [76, 4, 1, 2, 0]);
        assert_eq!(init_packets(Family::Ak), vec![{
            let mut v = vec![0u8; 64];
            v[0] = 16;
            v[1] = 170;
            v
        }]);
    }

    #[test]
    fn ag_and_ch_gen1() {
        let p = build(Family::Ag, Mode::Fps, &r(), Opts { fahrenheit: true, alarm: false });
        assert_eq!(&p[..6], &[16, 76, 0, 9, 9, 0], "two digits, clamped");
        let p = build(Family::ChGen1, Mode::Gpu, &r(), Opts::default());
        assert_eq!(&p[..11], &[16, 19, 4, 0, 4, 5, 19, 10, 0, 6, 1]);
    }

    #[test]
    fn pro_families() {
        let p = build(Family::Lq, Mode::Cpu, &r(), Opts::default());
        assert_eq!(&p[..7], &[16, 104, 1, 8, 12, 1, 2]);
        assert_eq!(u16::from_be_bytes([p[7], p[8]]), 120);
        assert_eq!(f32::from_be_bytes(p[10..14].try_into().unwrap()), 45.0);
        assert_eq!((p[14], u16::from_be_bytes([p[15], p[16]])), (37, 4500));
        assert_eq!(p[17] as u32, p[1..17].iter().map(|&b| b as u32).sum::<u32>() % 256);
        assert_eq!(p[18], 22);
        let p = build(Family::AkPro, Mode::Fps, &r(), Opts::default());
        assert_eq!(&p[1..8], &[104, 1, 4, 13, 1, 2, 8]);
        assert_eq!(u16::from_be_bytes([p[8], p[9]]), 144);
        assert_eq!((p[19], p[18] as u32), (22, p[1..18].iter().map(|&b| b as u32).sum::<u32>() % 256));
        let p = build(Family::Ld, Mode::Cpu, &r(), Opts::default());
        assert_eq!(&p[1..8], &[104, 1, 1, 11, 1, 2, 5]);
        assert_eq!(p[17], 22);
        // LD init checksums
        for pkt in init_packets(Family::Ld) {
            assert_eq!(pkt[7] as u32, pkt[1..7].iter().map(|&b| b as u32).sum::<u32>() % 256);
        }
    }

    #[test]
    fn lp_matrix() {
        let p = build(Family::Lp, Mode::Test, &r(), Opts::default());
        assert!(p[6..34].iter().all(|&b| b == 0xF7));
        let p = build(Family::Lp, Mode::Cpu, &r(), Opts::default());
        assert_eq!(&p[1..6], &[104, 1, 5, 29, 1]);
        assert_eq!(p[35], 22);
        // "4" top-left column at x=1: rows 1..3 lit (#.#, #.#, ###) -> rows 1,2,3 on
        let mut px = [[false; 14]; 14];
        draw_value(&mut px, 1, 45, Unit::Celsius);
        assert!(px[1][1] && px[2][1] && px[3][1] && !px[4][1]);
        let b = matrix_bytes(&px);
        // column 1: even rows 2 -> bit 32; odd rows 1,3 -> 16 | 32 at index 27-1
        assert_eq!((b[1], b[26]), (32, 16 | 32));
    }

    #[test]
    fn ch510_line() {
        let p = build(Family::Ch510, Mode::Cpu, &r(), Opts::default());
        assert_eq!(p, b"HLXDATA(37,45,0,0,C)\r\n");
    }

    #[test]
    fn report_ids_in_descriptor() {
        // usage page, usage, collection, report id 16, ..., end collection
        let with = [0x06, 0x00, 0xFF, 0x09, 0x01, 0xA1, 0x01, 0x85, 0x10, 0x95, 0x3F, 0xC0];
        let without = [0x06, 0x00, 0xFF, 0x09, 0x01, 0xA1, 0x01, 0x95, 0x40, 0x75, 0x08, 0xC0];
        assert!(has_report_ids(&with));
        assert!(!has_report_ids(&without));
    }
}
