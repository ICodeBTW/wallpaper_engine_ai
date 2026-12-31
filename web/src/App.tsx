import { useCallback, useEffect, useState, type FormEvent } from 'react';
import { motion, useReducedMotion, type Variants } from 'motion/react';
import {
  api,
  errorMessage,
  type ClipInfo,
  type EngineConfiguration,
  type EngineStatus,
  type FitMode,
  type SystemInfo,
} from './api';
import { ConfigurationCard, type SaveState } from './components/ConfigurationCard';
import { PreviewCard } from './components/PreviewCard';
import { StatusCard } from './components/StatusCard';
import { SystemCard } from './components/SystemCard';

export default function App() {
  const reduceMotion = useReducedMotion();
  const [status, setStatus] = useState<EngineStatus | null>(null);
  const [clips, setClips] = useState<ClipInfo[]>([]);
  const [system, setSystem] = useState<SystemInfo | null>(null);
  const [connected, setConnected] = useState<boolean | null>(null);
  const [liveError, setLiveError] = useState<string | null>(null);

  const [clipDir, setClipDir] = useState('');
  const [selectedClip, setSelectedClip] = useState('');
  const [folderClips, setFolderClips] = useState<string[]>([]);
  const [mute, setMute] = useState(true);
  const [fitMode, setFitMode] = useState<FitMode>('cover');
  const [changeFrequency, setChangeFrequency] = useState(3600);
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
      setSelectedClip(config.clip ?? '');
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

  useEffect(() => {
    const dir = clipDir.trim();
    if (!dir) {
      setFolderClips([]);
      return;
    }
    const handle = window.setTimeout(() => {
      api<{ clips: string[] }>(`/api/clip-folder?path=${encodeURIComponent(dir)}`)
        .then((result) => setFolderClips(result.clips))
        .catch(() => setFolderClips([]));
    }, 250);
    return () => window.clearTimeout(handle);
  }, [clipDir]);

  const handleClipDirChange = (value: string) => {
    setClipDir(value);
    setSelectedClip('');
  };

  const handleSave = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setSaveState({ kind: 'saving', message: 'Saving…' });
    try {
      await api<EngineConfiguration>('/api/config', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          clip_dir: clipDir.trim() || null,
          clip: selectedClip.trim() || null,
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
          <motion.div variants={cardVariants} className="min-w-0">
            <ConfigurationCard
              clipDir={clipDir}
              onClipDirChange={handleClipDirChange}
              selectedClip={selectedClip}
              onSelectedClipChange={setSelectedClip}
              folderClips={folderClips}
              mute={mute}
              onMuteChange={setMute}
              fitMode={fitMode}
              onFitModeChange={setFitMode}
              changeFrequency={changeFrequency}
              onChangeFrequency={setChangeFrequency}
              saveState={saveState}
              onSave={handleSave}
            />
          </motion.div>
          <motion.div variants={cardVariants} className="min-w-0">
            <PreviewCard status={status} clips={clips} />
          </motion.div>
          <motion.div variants={cardVariants} className="min-w-0">
            <StatusCard status={status} />
          </motion.div>
          <motion.div variants={cardVariants} className="min-w-0">
            <SystemCard system={system} liveError={liveError} />
          </motion.div>
        </motion.div>
      </main>
    </div>
  );
}