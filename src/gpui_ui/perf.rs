// Demo-only performance harness for the GPUI frontend. Armed by environment
// variables (reachable only through `--gpui --demo`), it never touches OS input:
//
//   ZAPIVE_GPUI_PERF=idle|scroll|startup
//   ZAPIVE_GPUI_PERF_SECS=<measure seconds, default 10>
//   ZAPIVE_GPUI_PERF_WARMUP_SECS=<settle seconds, default 3>
//   ZAPIVE_GPUI_PERF_CHATS=<synthetic chat count, default: the 12 demo chats>
//
// What is measured:
// - `frames`: next-frame ticks. GPUI runs next-frame callbacks at the start of a
//   frame, after the previous frame was drawn and presented, so the interval
//   between consecutive ticks is the cadence of presented frames. It is not the
//   number of `Render::render` calls (`renders`, reported separately).
// - `build_ms`: CPU time spent constructing rows/elements. It is not GPU time.
// - process memory, thread count and CPU time are read in-process (Windows) so
//   the numbers can be compared with `scripts/bench/Measure-Zapive.ps1` runs of
//   the Slint demo.
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::*;

const DEFAULT_SECS: u64 = 10;
const DEFAULT_WARMUP_SECS: u64 = 3;
const SLOW_FACTOR: f64 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Startup,
    Idle,
    Scroll,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub mode: Mode,
    pub secs: u64,
    pub warmup_secs: u64,
    pub chats: Option<usize>,
}

fn env_u64(name: &str) -> Option<u64> {
    std::env::var(name).ok()?.trim().parse().ok()
}

impl Config {
    pub fn from_env() -> Option<Config> {
        let mode = match std::env::var("ZAPIVE_GPUI_PERF").ok()?.trim() {
            "startup" => Mode::Startup,
            "idle" => Mode::Idle,
            "scroll" => Mode::Scroll,
            _ => return None,
        };
        Some(Config {
            mode,
            secs: env_u64("ZAPIVE_GPUI_PERF_SECS")
                .unwrap_or(DEFAULT_SECS)
                .max(1),
            warmup_secs: env_u64("ZAPIVE_GPUI_PERF_WARMUP_SECS").unwrap_or(DEFAULT_WARMUP_SECS),
            chats: chats_from_env(),
        })
    }
}

pub fn chats_from_env() -> Option<usize> {
    env_u64("ZAPIVE_GPUI_PERF_CHATS").map(|n| n.clamp(1, 1_000_000) as usize)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    pub working_set: u64,
    pub private_bytes: u64,
    pub cpu_ms: f64,
    pub threads: u32,
    pub uptime_ms: f64,
}

#[derive(Default)]
struct Inner {
    renders: u64,
    rows_built: u64,
    rows_time: Duration,
    render_time: Duration,
    vm_build: Option<(Duration, usize)>,
    first_frame: Option<Sample>,
    intervals_ms: Vec<f64>,
    last_tick: Option<Instant>,
}

#[derive(Clone, Default)]
pub struct Recorder(Rc<RefCell<Inner>>);

impl Recorder {
    pub fn note_render(&self, elapsed: Duration) {
        let mut inner = self.0.borrow_mut();
        inner.renders += 1;
        inner.render_time += elapsed;
    }

    pub fn note_rows(&self, rows: usize, elapsed: Duration) {
        let mut inner = self.0.borrow_mut();
        inner.rows_built += rows as u64;
        inner.rows_time += elapsed;
    }

    pub fn note_vm_build(&self, elapsed: Duration, items: usize) {
        self.0.borrow_mut().vm_build = Some((elapsed, items));
    }

    fn counters(&self) -> Counters {
        let inner = self.0.borrow();
        Counters {
            renders: inner.renders,
            rows_built: inner.rows_built,
            rows_time: inner.rows_time,
            render_time: inner.render_time,
        }
    }

    fn tick(&self, now: Instant) {
        let mut inner = self.0.borrow_mut();
        if let Some(prev) = inner.last_tick.replace(now) {
            inner.intervals_ms.push((now - prev).as_secs_f64() * 1000.0);
        }
    }

    fn reset_ticks(&self) {
        let mut inner = self.0.borrow_mut();
        inner.last_tick = None;
        inner.intervals_ms.clear();
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Counters {
    renders: u64,
    rows_built: u64,
    rows_time: Duration,
    render_time: Duration,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameStats {
    pub frames: usize,
    pub mean_ms: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
    pub slow: usize,
}

pub fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = ((p / 100.0) * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

pub fn frame_stats(intervals_ms: &[f64], slow_over_ms: f64) -> FrameStats {
    if intervals_ms.is_empty() {
        return FrameStats::default();
    }
    let mut sorted = intervals_ms.to_vec();
    sorted.sort_by(f64::total_cmp);
    FrameStats {
        frames: sorted.len(),
        mean_ms: sorted.iter().sum::<f64>() / sorted.len() as f64,
        p50_ms: percentile(&sorted, 50.0),
        p95_ms: percentile(&sorted, 95.0),
        p99_ms: percentile(&sorted, 99.0),
        max_ms: *sorted.last().unwrap_or(&0.0),
        slow: sorted.iter().filter(|v| **v > slow_over_ms).count(),
    }
}

type Drive = dyn Fn(u64, &mut Window, &mut App);

struct Run {
    cfg: Config,
    rec: Recorder,
    chats: usize,
    drive: Box<Drive>,
    refresh_ms: Option<f64>,
}

const MB: f64 = 1024.0 * 1024.0;

fn line(body: String) {
    println!("[gpui-perf] {body}");
}

fn describe(sample: &Sample) -> String {
    format!(
        "ws_mb={:.1} private_mb={:.1} threads={} cpu_ms={:.0} uptime_ms={:.0}",
        sample.working_set as f64 / MB,
        sample.private_bytes as f64 / MB,
        sample.threads,
        sample.cpu_ms,
        sample.uptime_ms
    )
}

impl Run {
    fn report(&self, begin: (Sample, Counters), end: (Sample, Counters), wall: Duration) {
        let (s0, c0) = begin;
        let (s1, c1) = end;
        let wall_ms = wall.as_secs_f64() * 1000.0;
        let cpu_ms = (s1.cpu_ms - s0.cpu_ms).max(0.0);
        let renders = c1.renders - c0.renders;
        let rows = c1.rows_built - c0.rows_built;
        let inner = self.rec.0.borrow();
        let slow_over = self.refresh_ms.map_or(f64::INFINITY, |r| r * SLOW_FACTOR);
        let stats = frame_stats(&inner.intervals_ms, slow_over);
        line(format!(
            "scenario={:?} chats={} measure_secs={:.1} refresh_ms={}",
            self.cfg.mode,
            self.chats,
            wall.as_secs_f64(),
            self.refresh_ms
                .map_or("unknown".into(), |r| format!("{r:.2}"))
        ));
        if self.cfg.mode == Mode::Scroll {
            line(format!(
                "frames={} fps={:.1} interval_ms mean={:.2} p50={:.2} p95={:.2} p99={:.2} max={:.2} slow(>{}x refresh)={}",
                stats.frames,
                stats.frames as f64 / wall.as_secs_f64().max(f64::EPSILON),
                stats.mean_ms,
                stats.p50_ms,
                stats.p95_ms,
                stats.p99_ms,
                stats.max_ms,
                SLOW_FACTOR,
                stats.slow
            ));
        }
        line(format!(
            "renders={} rows_built={} rows_per_render={:.1} build_ms rows={:.1} render={:.1}",
            renders,
            rows,
            if renders == 0 {
                0.0
            } else {
                rows as f64 / renders as f64
            },
            (c1.rows_time - c0.rows_time).as_secs_f64() * 1000.0,
            (c1.render_time - c0.render_time).as_secs_f64() * 1000.0
        ));
        line(format!(
            "cpu_ms={:.0} cpu_pct_of_one_core={:.2} ({})",
            cpu_ms,
            if wall_ms > 0.0 {
                cpu_ms / wall_ms * 100.0
            } else {
                0.0
            },
            describe(&s1)
        ));
        if let Some((elapsed, items)) = inner.vm_build {
            line(format!(
                "view_model_build_ms={:.2} items={}",
                elapsed.as_secs_f64() * 1000.0,
                items
            ));
        }
    }

    fn finish(&self, cx: &mut App) {
        line("done".into());
        cx.quit();
    }
}

pub fn start(
    cfg: Config,
    rec: Recorder,
    chats: usize,
    window: &mut Window,
    cx: &mut App,
    drive: impl Fn(u64, &mut Window, &mut App) + 'static,
) {
    let refresh = window
        .refresh_interval(cx)
        .map(|d| d.as_secs_f64() * 1000.0);
    line(format!(
        "armed mode={:?} chats={chats} warmup_secs={} secs={}",
        cfg.mode, cfg.warmup_secs, cfg.secs
    ));
    let run = Rc::new(Run {
        cfg,
        rec,
        chats,
        drive: Box::new(drive),
        refresh_ms: refresh,
    });

    let first = run.clone();
    window.on_next_frame(move |_, _| {
        let sample = sample();
        first.rec.0.borrow_mut().first_frame = Some(sample);
        line(format!(
            "first_frame startup_ms={:.0} {}",
            sample.uptime_ms,
            describe(&sample)
        ));
    });

    let exec = cx.background_executor().clone();
    let scenario = run.clone();
    window
        .spawn(cx, async move |cx| {
            exec.timer(Duration::from_secs(scenario.cfg.warmup_secs))
                .await;
            let begin = (sample(), scenario.rec.counters());
            line(format!("settled {}", describe(&begin.0)));
            match scenario.cfg.mode {
                Mode::Startup => {
                    let _ = cx.update(|_, cx| scenario.finish(cx));
                }
                Mode::Idle => {
                    let started = Instant::now();
                    exec.timer(Duration::from_secs(scenario.cfg.secs)).await;
                    let end = (sample(), scenario.rec.counters());
                    scenario.report(begin, end, started.elapsed());
                    let _ = cx.update(|_, cx| scenario.finish(cx));
                }
                Mode::Scroll => {
                    let run = scenario.clone();
                    let _ = cx.update(|window, _| {
                        run.rec.reset_ticks();
                        tick_chain(run, begin, Instant::now(), 0, window);
                    });
                }
            }
        })
        .detach();
}

fn tick_chain(
    run: Rc<Run>,
    begin: (Sample, Counters),
    started: Instant,
    n: u64,
    window: &mut Window,
) {
    window.on_next_frame(move |window, cx| {
        let now = Instant::now();
        run.rec.tick(now);
        let elapsed = now - started;
        if elapsed >= Duration::from_secs(run.cfg.secs) {
            let end = (sample(), run.rec.counters());
            run.report(begin, end, elapsed);
            run.finish(cx);
            return;
        }
        (run.drive)(n, window, cx);
        window.refresh();
        tick_chain(run, begin, started, n + 1, window);
    });
}

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;

    #[repr(C)]
    pub struct Counters {
        pub cb: u32,
        pub page_fault_count: u32,
        pub peak_working_set: usize,
        pub working_set: usize,
        pub quota_peak_paged: usize,
        pub quota_paged: usize,
        pub quota_peak_non_paged: usize,
        pub quota_non_paged: usize,
        pub pagefile: usize,
        pub peak_pagefile: usize,
        pub private_usage: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct FileTime {
        pub low: u32,
        pub high: u32,
    }

    impl FileTime {
        pub fn ticks(self) -> u64 {
            (u64::from(self.high) << 32) | u64::from(self.low)
        }
    }

    #[repr(C)]
    pub struct ThreadEntry {
        pub size: u32,
        pub usage: u32,
        pub thread_id: u32,
        pub owner_pid: u32,
        pub base_priority: i32,
        pub delta_priority: i32,
        pub flags: u32,
    }

    pub const TH32CS_SNAPTHREAD: u32 = 4;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn GetCurrentProcess() -> *mut c_void;
        pub fn GetCurrentProcessId() -> u32;
        pub fn K32GetProcessMemoryInfo(
            process: *mut c_void,
            counters: *mut Counters,
            cb: u32,
        ) -> i32;
        pub fn GetProcessTimes(
            process: *mut c_void,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        pub fn GetSystemTimeAsFileTime(file_time: *mut FileTime);
        pub fn CreateToolhelp32Snapshot(flags: u32, process_id: u32) -> *mut c_void;
        pub fn Thread32First(snapshot: *mut c_void, entry: *mut ThreadEntry) -> i32;
        pub fn Thread32Next(snapshot: *mut c_void, entry: *mut ThreadEntry) -> i32;
        pub fn CloseHandle(handle: *mut c_void) -> i32;
    }
}

#[cfg(windows)]
pub fn sample() -> Sample {
    use sys::*;
    let mut out = Sample::default();
    unsafe {
        let process = GetCurrentProcess();
        let pid = GetCurrentProcessId();

        let mut counters: Counters = std::mem::zeroed();
        counters.cb = std::mem::size_of::<Counters>() as u32;
        if K32GetProcessMemoryInfo(process, &mut counters, counters.cb) != 0 {
            out.working_set = counters.working_set as u64;
            out.private_bytes = counters.private_usage as u64;
        }

        let (mut creation, mut exit, mut kernel, mut user) = (
            FileTime::default(),
            FileTime::default(),
            FileTime::default(),
            FileTime::default(),
        );
        if GetProcessTimes(process, &mut creation, &mut exit, &mut kernel, &mut user) != 0 {
            out.cpu_ms = (kernel.ticks() + user.ticks()) as f64 / 10_000.0;
            let mut now = FileTime::default();
            GetSystemTimeAsFileTime(&mut now);
            out.uptime_ms = now.ticks().saturating_sub(creation.ticks()) as f64 / 10_000.0;
        }

        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if !snapshot.is_null() && snapshot as isize != -1 {
            let mut entry: ThreadEntry = std::mem::zeroed();
            entry.size = std::mem::size_of::<ThreadEntry>() as u32;
            let mut more = Thread32First(snapshot, &mut entry) != 0;
            while more {
                if entry.owner_pid == pid {
                    out.threads += 1;
                }
                entry.size = std::mem::size_of::<ThreadEntry>() as u32;
                more = Thread32Next(snapshot, &mut entry) != 0;
            }
            CloseHandle(snapshot);
        }
    }
    out
}

#[cfg(not(windows))]
pub fn sample() -> Sample {
    Sample::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_uses_nearest_rank() {
        let v: Vec<f64> = (1..=100).map(f64::from).collect();
        assert_eq!(percentile(&v, 50.0), 50.0);
        assert_eq!(percentile(&v, 95.0), 95.0);
        assert_eq!(percentile(&v, 99.0), 99.0);
        assert_eq!(percentile(&v, 100.0), 100.0);
        assert_eq!(percentile(&[], 50.0), 0.0);
        assert_eq!(percentile(&[7.0], 99.0), 7.0);
    }

    #[test]
    fn frame_stats_counts_slow_frames() {
        let stats = frame_stats(&[16.0, 17.0, 16.5, 40.0], 25.0);
        assert_eq!(stats.frames, 4);
        assert_eq!(stats.slow, 1);
        assert_eq!(stats.max_ms, 40.0);
        assert!((stats.mean_ms - 22.375).abs() < 1e-9);
        assert_eq!(frame_stats(&[], 25.0), FrameStats::default());
    }

    #[test]
    fn recorder_pairs_ticks_into_intervals() {
        let rec = Recorder::default();
        let t0 = Instant::now();
        rec.tick(t0);
        rec.tick(t0 + Duration::from_millis(16));
        rec.tick(t0 + Duration::from_millis(33));
        let intervals = rec.0.borrow().intervals_ms.clone();
        assert_eq!(intervals.len(), 2);
        assert!((intervals[0] - 16.0).abs() < 1e-6);
        rec.reset_ticks();
        assert!(rec.0.borrow().intervals_ms.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn sample_reads_the_current_process() {
        let s = sample();
        assert!(s.working_set > 0 && s.private_bytes > 0);
        assert!(s.threads >= 1);
        assert!(s.uptime_ms > 0.0);
    }
}
