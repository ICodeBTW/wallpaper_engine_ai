import {
  useCallback,
  useEffect,
  useState,
  type FormEvent,
  type ReactNode,
} from 'react';
import { AnimatePresence, motion, useReducedMotion, type Variants } from 'motion/react';
import { api, errorMessage, type EngineConfiguration, type EngineStatus, type ClipInfo, type SystemInfo } from './api';
import { FolderBrowser } from './components/FolderBrowser';
import { MonitorPreview } from './components/MonitorPreview';

const CARD =
  'rounded-2xl border border-white/[0.07] bg-ink-900/75 shadow-[0_18px_45px_-30px_rgba(0,0,0,0.9),inset_0_1px_0_rgba(255,255,255,0.04)] backdrop-blur-sm';
const CONTROL =
  'h-10 w-full rounded-lg border border-white/[0.08] bg-ink-850/90 px-3 text-sm text-ink-100 outline-none transition-colors duration-150 placeholder:text-ink-500 hover:border-white/[0.14] focus:border-accent-400/60 focus:ring-2 focus:ring-accent-400/20 motion-reduce:transition-none';

const FREQUENCY_PRESETS = [
  { label: '1 minute', value: 60 },
  { label: '5 minutes', value: 300 },
  { label: '10 minutes', value: 600 },
  { label: '15 minutes', value: 900 },
  { label: '30 minutes', value: 1800 },
  { label: '1 hour', value: 3600 },
  { label: '2 hours', value: 7200 },
  { label: '6 hours', value: 21600 },
  { label: '12 hours', value: 43200 },
  { label: '24 hours', value: 86400 },
];

type SaveState = { kind: 'idle' | 'saving' | 'saved' | 'error'; message: string };

function formatFrequency(seconds: number): string {
  if (seconds % 3600 === 0) return `${seconds / 3600}h`;
  if (seconds % 60 === 0) return `${seconds / 60}m`;
  return `${seconds}s`;
}

function formatBytes(bytes: number): string {
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(2)} GB`;
  return `${Math.round(bytes / 1024 ** 2)} MB`;
}

function basename(path: string | null): string {
  if (!path) return '';
  return path.split('/').filter(Boolean).pop() ?? path;
}

export default function App() {
  const reduceMotion = useReducedMotion();
  const [status, setStatus] = useState<EngineStatus | null>(null);
  const [clips, setClips] = useState<ClipInfo[]>([]);
  const [system, setSystem] = useState<SystemInfo | null>(null);
  const [connected, setConnected] = useState<boolean | null>(null);
  const [liveError, setLiveError] = useState<string | null>(null);

  const [clipDir, setClipDir] = useState('');
  const [mute, setMute] = useState(true);
  const [fitMode, setFitMode] = useState('cover');
  const [changeFrequency, setChangeFrequency] = useState(3600);
  const [browserOpen, setBrowserOpen] = useState(false);
  const [saveState, setSaveState] = useState<SaveState>({ kind: 'idle', message: '' });

  const refresh = useCallback(async () => {
    try {
      const [nextStatus, nextClips, nextSystem] = await Promise.all([
        api<EngineStatus>('/api/status'),
        api<{ clips: ClipInfo[] }>('/api/clips'),
        api<SystemInfo>('/api/system'),
      ]);
      setStatus(nextStatus);
      setClips(nextClips.clips);
      setSystem(nextSystem);
      setConnected(true);
      setLiveError(null);
    } catch (err) {
      setConnected(false);
      setLiveError(errorMessage(err));
    }
  }, []);

  const loadConfig = useCallback(async () => {
    try {
      const config = await api<EngineConfiguration>('/api/config');
      setClipDir(config.clip_dir ?? '');
      setMute(config.mute);
      setFitMode(config.fit_mode);
      setChangeFrequency(config.change_frequency);
    } catch (err) {
      setSaveState({ kind: 'error', message: errorMessage(err) });
    }
  }, []);

  useEffect(() => {
    void loadConfig();
    void refresh();
    const interval = window.setInterval(() => {
      if (document.visibilityState === 'visible') void refresh();
    }, 1500);
    return () => window.clearInterval(interval);
  }, [loadConfig, refresh]);

  const handleSave = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setSaveState({ kind: 'saving', message: 'Saving…' });
    try {
      await api<EngineConfiguration>('/api/config', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          clip_dir: clipDir.trim() || null,
          mute,
          fit_mode: fitMode,
          change_frequency: changeFrequency,
        }),
      });
      setSaveState({ kind: 'saved', message: 'Saved' });
      window.setTimeout(
        () =>
          setSaveState((current) =>
            current.kind === 'saved' ? { kind: 'idle', message: '' } : current,
          ),
        2200,
      );
      void refresh();
    } catch (err) {
      setSaveState({ kind: 'error', message: errorMessage(err) });
    }
  };

  const frequencyOptions = [...FREQUENCY_PRESETS];
  if (!frequencyOptions.some((option) => option.value === changeFrequency)) {
    frequencyOptions.push({
      label: `Custom (${formatFrequency(changeFrequency)})`,
      value: changeFrequency,
    });
    frequencyOptions.sort((left, right) => left.value - right.value);
  }

  const currentClipName = clips.find((clip) => clip.path === status?.current_clip)?.name
    ?? basename(status?.current_clip ?? null);

  const containerVariants: Variants = {
    hidden: {},
    show: { transition: { staggerChildren: reduceMotion ? 0 : 0.06 } },
  };
  const cardVariants: Variants = {
    hidden: { opacity: 0, y: reduceMotion ? 0 : 10 },
    show: {
      opacity: 1,
      y: 0,
      transition: { duration: reduceMotion ? 0 : 0.35, ease: [0.22, 1, 0.36, 1] },
    },
  };

  return (
    <div className="relative min-h-screen overflow-x-hidden bg-ink-950 text-ink-50">
      <div
        aria-hidden="true"
        className="pointer-events-none fixed inset-0 bg-[radial-gradient(circle_at_top,rgba(92,141,246,0.09),transparent_42%)]"
      />
      <div
        aria-hidden="true"
        className="pointer-events-none fixed inset-x-0 top-0 h-px bg-gradient-to-r from-transparent via-white/10 to-transparent"
      />

      <main className="relative mx-auto w-full max-w-6xl px-5 py-8 sm:px-8 sm:py-12">
        <header className="mb-8 flex flex-wrap items-end justify-between gap-4">
          <div>
            <div className="flex items-center gap-2 text-[11px] font-medium uppercase tracking-[0.22em] text-ink-400">
              <span className="h-1.5 w-1.5 rounded-full bg-accent-400 shadow-[0_0_10px_rgba(138,180,255,0.8)]" />
              Wallpaper Engine
            </div>
            <h1 className="mt-2 text-3xl font-semibold tracking-[-0.02em] text-ink-50 sm:text-[2rem]">
              Engine Settings
            </h1>
            <p className="mt-1.5 text-sm text-ink-400">
              Tune the Wallpaper Playlist and watch the applied clip live.
            </p>
          </div>
          <div className="flex items-center gap-2 rounded-full border border-white/[0.07] bg-ink-900/80 px-3 py-1.5 text-xs text-ink-300">
            <span
              className={`h-1.5 w-1.5 rounded-full ${
                connected === true
                  ? 'bg-ok-400 shadow-[0_0_8px_rgba(74,222,128,0.7)]'
                  : connected === false
                    ? 'bg-danger-400'
                    : 'bg-ink-500'
              }`}
            />
            {connected === true
              ? 'Daemon connected'
              : connected === false
                ? 'Daemon unreachable'
                : 'Connecting…'}
          </div>
        </header>

        {liveError && (
          <div
            role="alert"
            className="mb-6 rounded-xl border border-danger-400/25 bg-danger-400/[0.07] px-4 py-3 text-xs text-danger-400"
          >
            {liveError}
          </div>
        )}

        <motion.div
          variants={containerVariants}
          initial="hidden"
          animate="show"
          className="grid gap-5 lg:grid-cols-2"
        >
          <motion.section variants={cardVariants} className={`${CARD} p-5 sm:p-6`}>
            <SectionTitle icon="folder" title="Engine Configuration" />
            <form onSubmit={handleSave} className="mt-5 space-y-5">
              <div>
                <label htmlFor="clip_dir" className="mb-2 block text-sm font-medium text-ink-200">
                  Clip Folder
                </label>
                <div className="flex gap-2">
                  <input
                    id="clip_dir"
                    name="clip_dir"
                    type="text"
                    value={clipDir}
                    onChange={(event) => setClipDir(event.target.value)}
                    placeholder="/home/user/Videos/clips"
                    className={`${CONTROL} min-w-0 flex-1 font-mono text-xs`}
                  />
                  <button
                    id="browse"
                    type="button"
                    aria-expanded={browserOpen}
                    onClick={() => setBrowserOpen((open) => !open)}
                    className="inline-flex h-10 shrink-0 items-center gap-1.5 rounded-lg border border-white/[0.08] bg-ink-850/90 px-3 text-sm text-ink-200 transition-all duration-150 hover:border-white/[0.16] hover:bg-ink-800 active:scale-[0.98] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-400/50 motion-reduce:transition-none"
                  >
                    <FolderGlyph />
                    Browse
                  </button>
                </div>
                <FolderBrowser
                  open={browserOpen}
                  initialPath={clipDir}
                  onClose={() => setBrowserOpen(false)}
                  onUse={(path) => {
                    setClipDir(path);
                    setBrowserOpen(false);
                  }}
                />
                <p className="mt-2 text-xs text-ink-500">
                  Every playable file in this folder joins the Wallpaper Playlist.
                </p>
              </div>

              <div className="grid gap-5 sm:grid-cols-2">
                <div>
                  <label htmlFor="fit_mode" className="mb-2 block text-sm font-medium text-ink-200">
                    Fit Mode
                  </label>
                  <div className="relative">
                    <select
                      id="fit_mode"
                      name="fit_mode"
                      value={fitMode}
                      onChange={(event) => setFitMode(event.target.value)}
                      className={`${CONTROL} appearance-none pr-9`}
                    >
                      <option value="cover">Cover Fit</option>
                    </select>
                    <ChevronGlyph />
                  </div>
                </div>

                <div>
                  <label
                    htmlFor="change_frequency"
                    className="mb-2 block text-sm font-medium text-ink-200"
                  >
                    Change Frequency
                  </label>
                  <div className="relative">
                    <select
                      id="change_frequency"
                      name="change_frequency"
                      value={changeFrequency}
                      onChange={(event) => setChangeFrequency(Number(event.target.value))}
                      className={`${CONTROL} appearance-none pr-9`}
                    >
                      {frequencyOptions.map((option) => (
                        <option key={option.value} value={option.value}>
                          {option.label}
                        </option>
                      ))}
                    </select>
                    <ChevronGlyph />
                  </div>
                </div>
              </div>

              <div className="flex items-center justify-between gap-4 rounded-xl border border-white/[0.06] bg-ink-850/55 px-3.5 py-3">
                <div>
                  <label id="mute-label" htmlFor="mute" className="text-sm font-medium text-ink-200">
                    Mute
                  </label>
                  <p className="mt-0.5 text-xs text-ink-500">
                    Silence Wallpaper Clip audio by default.
                  </p>
                </div>
                <button
                  id="mute"
                  type="button"
                  role="switch"
                  aria-checked={mute}
                  aria-labelledby="mute-label"
                  onClick={() => setMute((current) => !current)}
                  className={`relative inline-flex h-6 w-10 shrink-0 items-center rounded-full border transition-colors duration-200 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-400/60 motion-reduce:transition-none ${
                    mute
                      ? 'border-accent-400/50 bg-accent-500/35'
                      : 'border-white/10 bg-ink-800'
                  }`}
                >
                  <motion.span
                    animate={{ x: mute ? 20 : 2 }}
                    transition={
                      reduceMotion
                        ? { duration: 0 }
                        : { type: 'spring', stiffness: 500, damping: 32, mass: 0.6 }
                    }
                    className="block h-[18px] w-[18px] rounded-full bg-ink-100 shadow-[0_2px_6px_rgba(0,0,0,0.45)]"
                  />
                </button>
              </div>

              <div className="flex items-center gap-3 pt-1">
                <button
                  type="submit"
                  disabled={saveState.kind === 'saving'}
                  className="inline-flex h-10 items-center justify-center rounded-lg bg-accent-500 px-4 text-sm font-medium text-ink-950 shadow-[inset_0_1px_0_rgba(255,255,255,0.25)] transition-all duration-150 hover:bg-accent-400 active:scale-[0.98] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-400/60 disabled:opacity-60 motion-reduce:transition-none"
                >
                  Save Changes
                </button>
                <AnimatePresence mode="wait" initial={false}>
                  {saveState.kind !== 'idle' && (
                    <motion.span
                      key={`${saveState.kind}-${saveState.message}`}
                      initial={{ opacity: 0, y: reduceMotion ? 0 : 4 }}
                      animate={{ opacity: 1, y: 0 }}
                      exit={{ opacity: 0, y: reduceMotion ? 0 : -4 }}
                      transition={{ duration: reduceMotion ? 0 : 0.18 }}
                      role={saveState.kind === 'error' ? 'alert' : 'status'}
                      className={`text-xs ${
                        saveState.kind === 'error' ? 'text-danger-400' : 'text-ink-300'
                      }`}
                    >
                      {saveState.message}
                    </motion.span>
                  )}
                </AnimatePresence>
              </div>
            </form>
          </motion.section>

          <motion.section variants={cardVariants} className={`${CARD} flex flex-col p-5 sm:p-6`}>
            <SectionTitle icon="monitor" title="Live Preview">
              <span className="flex items-center gap-1.5 rounded-full border border-white/[0.07] bg-ink-850/80 px-2.5 py-1 text-[10px] font-medium uppercase tracking-[0.16em] text-ink-400">
                <span className="h-1 w-1 rounded-full bg-ok-400" />
                Live
              </span>
            </SectionTitle>
            <div className="flex flex-1 items-center justify-center py-3">
              <MonitorPreview currentClip={status?.current_clip ?? null} clips={clips} />
            </div>
            <div className="mt-2 flex items-center justify-between gap-3 rounded-xl border border-white/[0.06] bg-ink-850/60 px-3.5 py-2.5">
              <div className="min-w-0">
                <p className="text-[10px] font-medium uppercase tracking-[0.16em] text-ink-500">
                  Now showing
                </p>
                <p
                  className="truncate text-sm text-ink-200"
                  title={status?.current_clip ?? undefined}
                >
                  {currentClipName || 'No Wallpaper Clip playing'}
                </p>
              </div>
              <span className="shrink-0 text-[11px] text-ink-500">
                {status?.playable_clip_count ?? 0}{' '}
                {(status?.playable_clip_count ?? 0) === 1 ? 'clip' : 'clips'}
              </span>
            </div>
          </motion.section>

          <motion.section variants={cardVariants} className={`${CARD} p-5 sm:p-6`}>
            <SectionTitle icon="activity" title="Engine Status" />
            <dl className="mt-5 space-y-4 text-sm">
              <div className="flex items-baseline justify-between gap-4 border-b border-white/[0.05] pb-4">
                <dt className="text-ink-400">Playable Wallpaper Clips</dt>
                <dd className="text-2xl font-semibold tabular-nums text-ink-50">
                  {status?.playable_clip_count ?? '—'}
                </dd>
              </div>
              <div>
                <dt className="mb-1.5 text-ink-400">Skipped files</dt>
                <dd>
                  {status && status.skipped_files.length > 0 ? (
                    <div className="flex flex-wrap gap-1.5">
                      {status.skipped_files.map((file) => (
                        <span
                          key={file}
                          className="rounded-md border border-danger-400/20 bg-danger-400/[0.07] px-2 py-0.5 font-mono text-[11px] text-danger-400"
                        >
                          {file}
                        </span>
                      ))}
                    </div>
                  ) : (
                    <span className="text-ink-500">None</span>
                  )}
                </dd>
              </div>
              <div>
                <dt className="mb-1.5 text-ink-400">Current Wallpaper Clip</dt>
                <dd className="break-all rounded-lg border border-white/[0.05] bg-ink-850/60 px-3 py-2 font-mono text-[11px] leading-relaxed text-ink-300">
                  {status?.current_clip ?? 'None'}
                </dd>
              </div>
            </dl>
          </motion.section>

          <motion.section variants={cardVariants} className={`${CARD} p-5 sm:p-6`}>
            <SectionTitle icon="system" title="System Info" />
            {system ? (
              <div className="mt-5 space-y-4">
                <dl className="space-y-2.5 text-sm">
                  <InfoRow label="Operating System" value={system.host.distro} />
                  <InfoRow label="Kernel" value={system.host.kernel} mono />
                  <InfoRow label="Architecture" value={system.host.arch} mono />
                  <InfoRow
                    label="Desktop"
                    value={`${system.session.desktop} · ${system.session.compositor}`}
                  />
                  <div className="flex items-center justify-between gap-4">
                    <dt className="text-ink-400">Surface Layer</dt>
                    <dd>
                      <span
                        className={`rounded-md border px-2 py-0.5 font-mono text-[11px] ${
                          system.session.has_drawback
                            ? 'border-warn-400/25 bg-warn-400/[0.08] text-warn-300'
                            : 'border-white/[0.08] bg-ink-850/60 text-ink-300'
                        }`}
                      >
                        {system.session.surface_layer}
                      </span>
                    </dd>
                  </div>
                </dl>

                <div
                  className={`rounded-xl border px-3.5 py-3 text-xs leading-relaxed ${
                    system.session.has_drawback
                      ? 'border-warn-400/25 bg-warn-400/[0.06] text-warn-300'
                      : 'border-white/[0.06] bg-ink-850/50 text-ink-400'
                  }`}
                >
                  {system.session.note}
                </div>

                <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
                  <PerformanceTile label="FPS" value={system.performance.fps.toFixed(1)} />
                  <PerformanceTile
                    label="CPU"
                    value={`${system.performance.cpu_percent.toFixed(1)}%`}
                  />
                  <PerformanceTile label="Memory" value={formatBytes(system.performance.rss_bytes)} />
                  <PerformanceTile label="Threads" value={String(system.performance.threads)} />
                </div>
              </div>
            ) : (
              <p className="mt-5 text-sm text-ink-500">
                {liveError ?? 'Reading system info…'}
              </p>
            )}
          </motion.section>
        </motion.div>
      </main>
    </div>
  );
}

function SectionTitle({
  icon,
  title,
  children,
}: {
  icon: 'folder' | 'monitor' | 'activity' | 'system';
  title: string;
  children?: ReactNode;
}) {
  return (
    <div className="flex items-center justify-between gap-3">
      <h2 className="flex items-center gap-2 text-[13px] font-medium uppercase tracking-[0.16em] text-ink-300">
        <SectionGlyph icon={icon} />
        {title}
      </h2>
      {children}
    </div>
  );
}

function SectionGlyph({ icon }: { icon: 'folder' | 'monitor' | 'activity' | 'system' }) {
  const paths: Record<string, string> = {
    folder: 'M2 5c0-.8.6-1.4 1.4-1.4h4l1.6 1.8h7.6c.8 0 1.4.6 1.4 1.4v7.2c0 .8-.6 1.4-1.4 1.4H3.4C2.6 15.4 2 14.8 2 14V5Z',
    monitor: 'M2 4.2h16v9.6H2zM7 17.5h6M10 13.8v3.7',
    activity: 'M2 10h4l2-5 4 10 2-5h4',
    system: 'M4 4h12a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1ZM7 18h6M10 15v3',
  };
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 20 20"
      className="h-3.5 w-3.5 shrink-0 text-ink-500"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.4"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d={paths[icon]} />
    </svg>
  );
}

function FolderGlyph() {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 16 16"
      className="h-3.5 w-3.5 text-ink-400"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.4"
    >
      <path
        d="M1.8 4.2c0-.66.54-1.2 1.2-1.2h3l1.3 1.5h5.7c.66 0 1.2.54 1.2 1.2v6.1c0 .66-.54 1.2-1.2 1.2H3c-.66 0-1.2-.54-1.2-1.2V4.2Z"
        strokeLinejoin="round"
      />
    </svg>
  );
}

function ChevronGlyph() {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 16 16"
      className="pointer-events-none absolute right-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-ink-500"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
    >
      <path d="m4 6 4 4 4-4" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

function InfoRow({ label, value, mono = false }: { label: string; value: string; mono?: boolean }) {
  return (
    <div className="flex items-baseline justify-between gap-4">
      <dt className="shrink-0 text-ink-400">{label}</dt>
      <dd
        className={`truncate text-right text-ink-200 ${mono ? 'font-mono text-xs' : ''}`}
        title={value}
      >
        {value || '—'}
      </dd>
    </div>
  );
}

function PerformanceTile({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-xl border border-white/[0.06] bg-ink-850/55 px-3 py-2.5">
      <p className="text-[10px] font-medium uppercase tracking-[0.14em] text-ink-500">{label}</p>
      <p className="mt-1 truncate text-sm font-medium tabular-nums text-ink-100">{value}</p>
    </div>
  );
}