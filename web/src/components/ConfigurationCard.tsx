import { useState, type FormEvent } from 'react';
import { AnimatePresence, motion, useReducedMotion } from 'motion/react';
import type { FitMode } from '../api';
import { FolderBrowser } from './FolderBrowser';
import { CARD, CONTROL, ChevronGlyph, FolderGlyph, SectionTitle } from './ui';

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

export type SaveState = { kind: 'idle' | 'saving' | 'saved' | 'error'; message: string };

function formatFrequency(seconds: number): string {
  if (seconds % 3600 === 0) return `${seconds / 3600}h`;
  if (seconds % 60 === 0) return `${seconds / 60}m`;
  return `${seconds}s`;
}

interface ConfigurationCardProps {
  clipDir: string;
  onClipDirChange: (value: string) => void;
  selectedClip: string;
  onSelectedClipChange: (value: string) => void;
  folderClips: string[];
  mute: boolean;
  onMuteChange: (value: boolean) => void;
  fitMode: FitMode;
  onFitModeChange: (value: FitMode) => void;
  changeFrequency: number;
  onChangeFrequency: (value: number) => void;
  saveState: SaveState;
  onSave: (event: FormEvent<HTMLFormElement>) => void;
}

export function ConfigurationCard({
  clipDir,
  onClipDirChange,
  selectedClip,
  onSelectedClipChange,
  folderClips,
  mute,
  onMuteChange,
  fitMode,
  onFitModeChange,
  changeFrequency,
  onChangeFrequency,
  saveState,
  onSave,
}: ConfigurationCardProps) {
  const reduceMotion = useReducedMotion();
  const [browserOpen, setBrowserOpen] = useState(false);

  const clipOptions =
    selectedClip && !folderClips.includes(selectedClip)
      ? [...folderClips, selectedClip]
      : folderClips;

  const frequencyOptions = [...FREQUENCY_PRESETS];
  if (!frequencyOptions.some((option) => option.value === changeFrequency)) {
    frequencyOptions.push({
      label: `Custom (${formatFrequency(changeFrequency)})`,
      value: changeFrequency,
    });
    frequencyOptions.sort((left, right) => left.value - right.value);
  }

  return (
    <section className={`${CARD} h-full p-5 sm:p-6`}>
      <SectionTitle icon="folder" title="Engine Configuration" />
      <form onSubmit={onSave} className="mt-5 space-y-5">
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
              onChange={(event) => onClipDirChange(event.target.value)}
              placeholder="/home/user/Videos/clips"
              className={`${CONTROL} min-w-0 flex-1 font-mono text-xs`}
            />
            <button
              id="browse"
              type="button"
              aria-expanded={browserOpen}
              onClick={() => setBrowserOpen((open) => !open)}
              className="inline-flex h-10 shrink-0 items-center gap-1.5 rounded-lg border border-white/[0.08] bg-ink-850/90 px-3 text-sm text-ink-200 transition-all duration-150 hover:border-white/[0.16] hover:bg-ink-800 active:scale-[0.98] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-400/50 motion-reduce:transition-none motion-reduce:active:scale-100"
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
              onClipDirChange(path);
              setBrowserOpen(false);
            }}
          />
          <p className="mt-2 text-xs text-ink-500">
            Every playable file in this folder joins the Wallpaper Playlist unless a Selected Clip
            is chosen.
          </p>
        </div>

        <div>
          <label htmlFor="clip" className="mb-2 block text-sm font-medium text-ink-200">
            Selected Clip
          </label>
          <div className="relative">
            <select
              id="clip"
              name="clip"
              value={selectedClip}
              onChange={(event) => onSelectedClipChange(event.target.value)}
              className={`${CONTROL} appearance-none pr-9`}
            >
              <option value="">All clips in the folder</option>
              {clipOptions.map((clip) => (
                <option key={clip} value={clip}>
                  {clip}
                </option>
              ))}
            </select>
            <ChevronGlyph />
          </div>
          <p className="mt-2 text-xs text-ink-500">
            Play only this Wallpaper Clip, or leave it on All clips to play the whole Clip Folder.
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
                onChange={(event) => {
                  if (event.target.value === 'cover') onFitModeChange(event.target.value);
                }}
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
                onChange={(event) => onChangeFrequency(Number(event.target.value))}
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
            onClick={() => onMuteChange(!mute)}
            className={`relative inline-flex h-6 w-10 shrink-0 items-center rounded-full border transition-colors duration-200 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-400/60 motion-reduce:transition-none ${
              mute ? 'border-accent-400/50 bg-accent-500/35' : 'border-white/10 bg-ink-800'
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
            className="inline-flex h-10 items-center justify-center rounded-lg bg-accent-500 px-4 text-sm font-medium text-ink-950 shadow-[inset_0_1px_0_rgba(255,255,255,0.25)] transition-all duration-150 hover:bg-accent-400 active:scale-[0.98] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-400/60 disabled:opacity-60 motion-reduce:transition-none motion-reduce:active:scale-100"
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
    </section>
  );
}