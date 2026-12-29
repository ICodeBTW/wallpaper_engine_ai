use std::env;
use std::fs;
use std::time::Instant;

use serde::Serialize;

use crate::is_plasma_session;

#[derive(Clone, Debug, Serialize)]
pub(super) struct SystemInfo {
    host: HostInfo,
    session: SessionSystemInfo,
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
    fn cpu_percent(&mut self) -> f64 {
        let now = Instant::now();
        let Some(ticks) = process_cpu_ticks() else {
            return 0.0;
        };
        let percent = match self.last {
            Some((previous_time, previous_ticks)) => {
                let elapsed = now.duration_since(previous_time).as_secs_f64();
                let delta_ticks = ticks.saturating_sub(previous_ticks);
                if elapsed > 0.0 {
                    let clock_ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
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

pub(super) fn collect(fps: f64, sampler: &mut CpuSampler) -> SystemInfo {
    let host = host_info();
    let session = session_info();
    let (rss_bytes, threads) = process_memory_and_threads();
    SystemInfo {
        host,
        session,
        performance: PerformanceInfo {
            fps: if fps.is_finite() { fps } else { 0.0 },
            cpu_percent: sampler.cpu_percent(),
            rss_bytes,
            threads,
        },
    }
}

fn host_info() -> HostInfo {
    HostInfo {
        distro: distro_name(),
        kernel: fs::read_to_string("/proc/sys/kernel/osrelease")
            .map(|value| value.trim().to_string())
            .unwrap_or_default(),
        arch: env::consts::ARCH.to_string(),
    }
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

fn session_info() -> SessionSystemInfo {
    let current_desktop = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let session_desktop = env::var("XDG_SESSION_DESKTOP").unwrap_or_default();
    let desktop_raw = if !current_desktop.is_empty() {
        current_desktop.clone()
    } else if !session_desktop.is_empty() {
        session_desktop.clone()
    } else {
        String::new()
    };
    let lower = desktop_raw.to_ascii_lowercase();
    let hyprland =
        env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() || lower.contains("hyprland");
    let sway = env::var_os("SWAYSOCK").is_some() || lower.contains("sway");
    let plasma = is_plasma_session() || lower.contains("kde") || lower.contains("plasma");
    let mutter = lower.contains("gnome") || lower.contains("mutter");
    let (desktop, compositor) = if plasma {
        ("KDE Plasma".to_string(), "KWin".to_string())
    } else if hyprland {
        ("Hyprland".to_string(), "Hyprland".to_string())
    } else if sway {
        ("Sway".to_string(), "Sway".to_string())
    } else if mutter {
        ("GNOME".to_string(), "Mutter".to_string())
    } else if desktop_raw.is_empty() {
        ("Unknown".to_string(), "Wayland compositor".to_string())
    } else {
        (desktop_raw.clone(), desktop_raw)
    };
    let (surface_layer, has_drawback, note) = if plasma {
        (
            "Bottom".to_string(),
            true,
            "KWin stacks the Background layer below Plasma's desktop window; the engine uses the Bottom layer on Plasma, which covers desktop icons.".to_string(),
        )
    } else if mutter {
        (
            "Unsupported".to_string(),
            true,
            "Mutter does not implement layer-shell, so the daemon cannot present a Background Surface on GNOME.".to_string(),
        )
    } else if hyprland || sway || lower.contains("wlroots") {
        (
            "Background".to_string(),
            false,
            "Background layer renders behind desktop icons and windows.".to_string(),
        )
    } else {
        (
            "Background".to_string(),
            false,
            "Background layer presentation; compositor-specific stacking may vary.".to_string(),
        )
    };
    SessionSystemInfo {
        desktop,
        compositor,
        surface_layer,
        has_drawback,
        note,
    }
}

fn process_cpu_ticks() -> Option<u64> {
    let stat = fs::read_to_string("/proc/self/stat").ok()?;
    let fields = stat.rsplit_once(')')?.1.split_whitespace();
    let tokens: Vec<&str> = fields.collect();
    let utime = tokens.get(11)?.parse::<u64>().ok()?;
    let stime = tokens.get(12)?.parse::<u64>().ok()?;
    Some(utime.saturating_add(stime))
}

fn process_memory_and_threads() -> (u64, usize) {
    let Ok(status) = fs::read_to_string("/proc/self/status") else {
        return (0, 0);
    };
    let mut rss_bytes = 0;
    let mut threads = 0;
    for line in status.lines() {
        if let Some(value) = line.strip_prefix("VmRSS:") {
            if let Some(kb) = value
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u64>().ok())
            {
                rss_bytes = kb * 1024;
            }
        } else if let Some(value) = line.strip_prefix("Threads:")
            && let Some(count) = value
                .split_whitespace()
                .next()
                .and_then(|value| value.parse::<usize>().ok())
        {
            threads = count;
        }
    }
    (rss_bytes, threads)
}
