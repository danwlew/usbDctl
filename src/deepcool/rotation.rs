//! Auto-rotacja trybów ekranu: kolejne kroki z własnym czasem i warunkiem obciążenia.

use super::Step;
use super::protocol::{Mode, Readings};

fn eligible(step: &Step, r: &Readings) -> bool {
    // krok gry tylko wtedy, gdy PresentMon mierzy grę
    if step.mode == Mode::Fps && r.fps.is_none() {
        return false;
    }
    match step.min_usage {
        None => true,
        Some(min) => {
            let u = if matches!(step.mode, Mode::Gpu | Mode::GpuUsage | Mode::Fps) {
                r.gpu(&step.gpu).map_or(r.gpu_usage, |g| g.usage)
            } else {
                r.cpu_usage
            };
            u.is_some_and(|u| u >= min)
        }
    }
}

pub struct Rotator {
    steps: Vec<Step>,
    index: usize,
    elapsed: f64,
    started: bool,
}

impl Rotator {
    pub fn new(steps: Vec<Step>) -> Self {
        assert!(!steps.is_empty());
        Rotator { steps, index: 0, elapsed: 0.0, started: false }
    }

    /// Krok do pokazania po upływie `dt` sekund od poprzedniego wywołania.
    pub fn current(&mut self, r: &Readings, dt: f64) -> &Step {
        if !self.started {
            self.started = true;
            self.index = self.next_eligible(r, true);
        } else {
            self.elapsed += dt;
            let cur = &self.steps[self.index];
            if self.elapsed >= cur.seconds || !eligible(cur, r) {
                self.index = self.next_eligible(r, false);
                self.elapsed = 0.0;
            }
        }
        &self.steps[self.index]
    }

    /// Numer bieżącego kroku (od 0).
    pub fn index(&self) -> usize {
        self.index
    }

    fn next_eligible(&self, r: &Readings, include_self: bool) -> usize {
        let n = self.steps.len();
        let offsets = if include_self { 0..n } else { 1..n + 1 };
        for off in offsets {
            let i = (self.index + off) % n;
            if eligible(&self.steps[i], r) {
                return i;
            }
        }
        // żaden krok nie spełnia warunku — pierwszy bez warunku albo pierwszy w ogóle
        self.steps.iter().position(|s| s.min_usage.is_none()).unwrap_or(0)
    }
}

/// Odcinek osi czasu: (numer kroku, początek [s], długość [s]).
pub type Segment = (usize, f64, f64);

/// Symulacja rotacji przy stałych odczytach — do podglądu w konfiguratorze.
pub fn timeline(steps: &[Step], r: &Readings, horizon_s: f64) -> Vec<Segment> {
    const DT: f64 = 0.25;
    let mut out: Vec<Segment> = Vec::new();
    if steps.is_empty() {
        return out;
    }
    let mut rot = Rotator::new(steps.to_vec());
    let mut t = 0.0;
    while t < horizon_s {
        rot.current(r, if t == 0.0 { 0.0 } else { DT });
        let i = rot.index();
        match out.last_mut() {
            Some((li, _, len)) if *li == i => *len += DT,
            _ => out.push((i, t, DT)),
        }
        t += DT;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_segments() {
        let steps = vec![step(Mode::Cpu, 10.0, None), step(Mode::Gpu, 5.0, Some(20.0))];
        let busy = Readings { gpu_usage: Some(50.0), ..Default::default() };
        assert_eq!(timeline(&steps, &busy, 30.0), vec![(0, 0.0, 10.0), (1, 10.0, 5.0), (0, 15.0, 10.0), (1, 25.0, 5.0)]);
        let idle = Readings::default();
        assert_eq!(timeline(&steps, &idle, 30.0), vec![(0, 0.0, 30.0)]);
    }

    fn step(mode: Mode, seconds: f64, min_usage: Option<f64>) -> Step {
        Step { mode, seconds, min_usage, gpu: String::new() }
    }

    #[test]
    fn durations() {
        let mut rot = Rotator::new(vec![step(Mode::Cpu, 3.0, None), step(Mode::Gpu, 2.0, None)]);
        let r = Readings::default();
        let seq: Vec<Mode> = (0..8).map(|_| rot.current(&r, 1.0).mode).collect();
        use Mode::*;
        assert_eq!(seq, [Cpu, Cpu, Cpu, Gpu, Gpu, Cpu, Cpu, Cpu]);
    }

    #[test]
    fn fps_step_only_while_gaming() {
        let mut rot = Rotator::new(vec![step(Mode::Cpu, 2.0, None), step(Mode::Fps, 2.0, None)]);
        let idle = Readings::default();
        let game = Readings { fps: Some(120.0), ..Default::default() };
        for _ in 0..4 {
            assert_eq!(rot.current(&idle, 1.0).mode, Mode::Cpu);
        }
        // gra ruszyła: krok CPU dobiega końca, potem FPS
        assert!((0..3).any(|_| rot.current(&game, 1.0).mode == Mode::Fps));
        assert_eq!(rot.current(&idle, 1.0).mode, Mode::Cpu, "gra zamknięta — od razu dalej");
    }

    #[test]
    fn min_usage_skips_idle_gpu() {
        let mut rot = Rotator::new(vec![step(Mode::Cpu, 2.0, None), step(Mode::Gpu, 2.0, Some(20.0))]);
        let idle = Readings { gpu_usage: Some(3.0), ..Default::default() };
        let busy = Readings { gpu_usage: Some(90.0), ..Default::default() };
        for _ in 0..5 {
            assert_eq!(rot.current(&idle, 1.0).mode, Mode::Cpu);
        }
        // GPU pod obciążeniem: krok CPU dobiega końca, potem GPU
        assert_eq!(rot.current(&busy, 1.0).mode, Mode::Cpu);
        assert_eq!(rot.current(&busy, 1.0).mode, Mode::Gpu);
        // GPU przestało pracować — od razu CPU
        assert_eq!(rot.current(&idle, 1.0).mode, Mode::Cpu);
    }
}

#[cfg(test)]
mod multi_gpu {
    use super::*;
    use crate::deepcool::protocol::GpuReadings;

    #[test]
    fn steps_per_gpu() {
        let g = |name: &str, usage: f64, temp: f64| GpuReadings {
            name: name.into(),
            usage: Some(usage),
            temp: Some(temp),
            ..Default::default()
        };
        let r = Readings { gpu_usage: Some(1.0), gpus: vec![g("Radeon 780M", 2.0, 40.0), g("RTX 4090", 95.0, 70.0)], ..Default::default() };
        let step = |gpu: &str| Step { mode: Mode::Gpu, seconds: 2.0, min_usage: Some(20.0), gpu: gpu.into() };
        // only the busy card passes its own threshold
        let mut rot = Rotator::new(vec![step("radeon"), step("rtx")]);
        assert_eq!(rot.current(&r, 0.0).gpu, "rtx");
        assert_eq!(r.with_gpu("RADEON").gpu_temp, Some(40.0));
        assert_eq!(r.with_gpu("").gpu_usage, Some(1.0), "empty = the chosen GPU");
        assert_eq!(r.with_gpu("gone").gpu_usage, Some(1.0));
    }
}
