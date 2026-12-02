//! Ikona programu (okno, zasobnik, instalator), rysowana w kodzie.

/// Ikona 32×32: niebieski kwadrat z jasnym „paskiem ekranu” i trzema słupkami.
pub fn icon_rgba() -> (Vec<u8>, u32) {
    const N: u32 = 32;
    let mut px = vec![0u8; (N * N * 4) as usize];
    let corner = |x: i32, y: i32| {
        let r = 6;
        let cx = if x < r { r } else if x > 31 - r { 31 - r } else { x };
        let cy = if y < r { r } else if y > 31 - r { 31 - r } else { y };
        (x - cx).pow(2) + (y - cy).pow(2) <= r * r
    };
    for y in 0..N as i32 {
        for x in 0..N as i32 {
            let i = ((y as u32 * N + x as u32) * 4) as usize;
            if !corner(x, y) {
                continue;
            }
            let mut c = [40u8, 104, 180, 255];
            // pasek ekranu
            if (5..27).contains(&x) && (20..26).contains(&y) {
                c = [225, 240, 255, 255];
            }
            // słupki obciążenia
            for (bx, top) in [(7, 12), (14, 7), (21, 10)] {
                if (bx..bx + 4).contains(&x) && (top..17).contains(&y) {
                    c = [120, 220, 140, 255];
                }
            }
            px[i..i + 4].copy_from_slice(&c);
        }
    }
    (px, N)
}
