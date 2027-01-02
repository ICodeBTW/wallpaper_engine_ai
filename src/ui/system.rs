use std::env;
use std::fs;
use std::sync::OnceLock;
use std::time::Instant;

use serde::Serialize;

use crate::is_plasma_session;

static HOST: OnceLock<HostInfo> = OnceLock::new();
static SESSION: OnceLock<SessionSystemInfo> = OnceLock::new();
static CLOCK_TICKS: OnceLock<f64> = OnceLock::new();
static PAGE_SIZE: OnceLock<u64> = OnceLock::new();

#[derive(Clone, Debug, Serialize)]
pub(super) struct SystemInfo<'a> {
    host: &'a HostInfo,
    session: &'a SessionSystemInfo,
    performance: PerformanceInfo,
}

#[derive(Clone, Debug, Serialize)]
struct HostInfo {
    distro: String,
    kernel: String,
    arch: String,
}

#[derive(Clone, Debug, Serialize)]
struct SessionSystemInfo {
    desktop: String,
    compositor: String,
    surface_layer: String,
    has_drawback: bool,
    note: String,
}

#[derive(Clone, Debug, Serialize)]
struct PerformanceInfo {
    fps: f64,
    cpu_percent: f64,
    rss_bytes: u64,
    threads: usize,
}

#[derive(Default)]
pub(super) struct CpuSampler {
    last: Option<(Instant, u64)>,
}

impl CpuSampler {
    fn cpu_percent(&mut self, ticks: u64) -> f64 {
        let now = Instant::now();
        let percent = match self.last {
            Some((previous_time, previous_ticks)) => {
                let elapsed = now.duration_since(previous_time).as_secs_f64();
                let delta_ticks = ticks.saturating_sub(previous_ticks);
                if elapsed > 0.0 {
                    let clock_ticks = *CLOCK_TICKS
                        .get_or_init(|| unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64);
                    (delta_ticks as f64 / clock_ticks / elapsed * 100.0).max(0.0)
                } else {
                    0.0
                }
            }
            None => 0.0,
        };
        self.last = Some((now, ticks));
        percent
    }
}

struct ProcessStat {
    cpu_ticks: u64,
    threads: usize,
}

pub(super) fn collect(fps: f64, sampler: &mut CpuSampler) -> SystemInfo<'static> {
    let host = host_info();
    let session = session_info();
    let stat = process_stat();
    let (cpu_percent, threads) = match stat {
        Some(stat) => (sampler.cpu_percent(stat.cpu_ticks), stat.threads),
        None => (0.0, 0),
    };
    SystemInfo {
        host,
        session,
        performance: PerformanceInfo {
            fps: if fps.is_finite() { fps } else { 0.0 },
            cpu_percent,
            rss_bytes: process_rss_bytes(),
            threads,
        },
    }
}

fn host_info() -> &'static HostInfo {
    HOST.get_or_init(|| HostInfo {
        distro: distro_name(),
        kernel: fs::read_to_string("/proc/sys/kernel/osrelease")
            .map(|value| value.trim().to_string())
            .unwrap_or_default(),
        arch: env::consts::ARCH.to_string(),
    })
}

fn distro_name() -> String {
    let Ok(contents) = fs::read_to_string("/etc/os-release") else {
        return env::consts::OS.to_string();
    };
    let mut name = None;
    let mut pretty = None;
    for line in contents.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"').to_string();
        match key.trim() {
            "PRETTY_NAME" => pretty = Some(value),
            "NAME" => name = Some(value),
            _ => {}
        }
    }
    pretty
        .or(name)
        .unwrap_or_else(|| env::consts::OS.to_string())
}

struct SessionDescriptor {
    desktop: String,
    compositor: String,
    surface_layer: &'static str,
    has_drawback: bool,
    note: &'static str,
}

fn session_info() -> &'static SessionSystemInfo {
    SESSION.get_or_init(|| {
        let descriptor = session_descriptor();
        SessionSystemInfo {
            desktop: descriptor.desktop,
            compositor: descriptor.compositor,
            surface_layer: descriptor.surface_layer.to_string(),
            has_drawback: descriptor.has_drawback,
            note: descriptor.note.to_string(),
        }
    })
}

fn session_descriptor() -> SessionDescriptor {
    let current_desktop = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let session_desktop = env::var("XDG_SESSION_DESKTOP").unwrap_or_default();
    let desktop_raw = if !current_desktop.is_empty() {
        current_desktop
    } else if !session_desktop.is_empty() {
        session_desktop
    } else {
        String::new()
    };
    let lower = desktop_raw.to_ascii_lowercase();
    let hyprland =
        env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() || lower.contains("hyprland");
    let sway = env::var_os("SWAYSOCK").is_some() || lower.contains("sway");
    let plasma = is_plasma_session();
    let mutter = lower.contains("gnome") || lower.contains("mutter");
    if plasma {
        SessionDescriptor {
            desktop: "KDE Plasma".to_string(),
            compositor: "KWin".to_string(),
            surface_layer: "Bottom",
            has_drawback: true,
            note: "KWin stacks the Background Surface below Plasma's desktop window; the engine uses the Bottom layer on Plasma, which covers desktop icons.",
        }
    } else if hyprland {
        SessionDescriptor {
            desktop: "Hyprland".to_string(),
            compositor: "Hyprland".to_string(),
            surface_layer: "Background",
            has_drawback: false,
            note: "The Background Surface renders behind desktop icons and windows.",
        }
    } else if sway {
        SessionDescriptor {
            desktop: "Sway".to_string(),
            compositor: "Sway".to_string(),
            surface_layer: "Background",
            has_drawback: false,
            note: "The Background Surface renders behind desktop icons and windows.",
        }
    } else if mutter {
        SessionDescriptor {
            desktop: "GNOME".to_string(),
            compositor: "Mutter".to_string(),
            surface_layer: "Unsupported",
            has_drawback: true,
            note: "Mutter does not implement layer-shell, so the daemon cannot present a Background Surface on GNOME.",
        }
    } else if desktop_raw.is_empty() {
        SessionDescriptor {
            desktop: "Unknown".to_string(),
            compositor: "Wayland compositor".to_string(),
            surface_layer: "Background",
            has_drawback: false,
            note: "The Background Surface is used; compositor-specific stacking may vary.",
        }
    } else {
        SessionDescriptor {
            desktop: desktop_raw.clone(),
            compositor: desktop_raw,
            surface_layer: "Background",
            has_drawback: false,
            note: "The Background Surface is used; compositor-specific stacking may vary.",
        }
    }
}

fn process_stat() -> Option<ProcessStat> {
    let stat = fs::read_to_string("/proc/self/stat").ok()?;
    let rest = stat.rsplit_once(')')?.1;
    let mut fields = rest.split_whitespace();
    let utime = fields.nth(11)?.parse::<u64>().ok()?;
    let stime = fields.next()?.parse::<u64>().ok()?;
    let threads = fields.nth(4)?.parse::<usize>().ok()?;
    Some(ProcessStat {
        cpu_ticks: utime.saturating_add(stime),
        threads,
    })
}

fn process_rss_bytes() -> u64 {
    let Ok(statm) = fs::read_to_string("/proc/self/statm") else {
        return 0;
    };
    let Some(pages) = statm
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse::<u64>().ok())
    else {
        return 0;
    };
    let page_size =
        *PAGE_SIZE.get_or_init(|| unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(1) as u64);
    pages.saturating_mul(page_size)
}
