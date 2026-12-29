import { useEffect, useState } from 'react';
import { AnimatePresence, motion, useReducedMotion } from 'motion/react';
import { mediaUrl, type ClipInfo } from '../api';

interface MonitorPreviewProps {
  currentClip: string | null;
  clips: ClipInfo[];
}

export function MonitorPreview({ currentClip, clips }: MonitorPreviewProps) {
  const reduceMotion = useReducedMotion();
  const clip = clips.find((entry) => entry.path === currentClip);
  const clipIndex = clip ? clip.index : -1;
  const [failedIndex, setFailedIndex] = useState<number | null>(null);

  useEffect(() => {
    if (clipIndex >= 0 && failedIndex !== null && failedIndex !== clipIndex) {
      setFailedIndex(null);
    }
  }, [clipIndex, failedIndex]);

  const showVideo = clipIndex >= 0 && failedIndex !== clipIndex;

  return (
    <div className="relative mx-auto w-full max-w-[330px] select-none px-4 pt-5 pb-3">
      <div
        aria-hidden="true"
        className="pointer-events-none absolute inset-x-6 top-8 bottom-10 rounded-[36px] bg-[radial-gradient(ellipse_at_top,rgba(138,180,255,0.18),rgba(92,141,246,0.05)_45%,transparent_72%)] blur-2xl"
      />

      <div className="relative rounded-[20px] border border-white/[0.09] bg-gradient-to-b from-[#25282d] via-[#1a1c20] to-[#111214] p-2 shadow-[0_24px_55px_-25px_rgba(0,0,0,0.95),inset_0_1px_0_rgba(255,255,255,0.08)]">
        <div className="relative aspect-video overflow-hidden rounded-[12px] bg-black ring-1 ring-white/[0.06] shadow-[inset_0_0_0_1px_rgba(255,255,255,0.03)]">
          <AnimatePresence initial={false}>
            {showVideo ? (
              <motion.div
                key={clipIndex}
                initial={{ opacity: 0 }}
                animate={{ opacity: 1 }}
                exit={{ opacity: 0 }}
                transition={{ duration: reduceMotion ? 0 : 0.35, ease: 'easeOut' }}
                className="absolute inset-0"
              >
                <video
                  src={mediaUrl(clipIndex)}
                  autoPlay
                  muted
                  loop
                  playsInline
                  preload="auto"
                  aria-label={`Live Preview of ${clip?.name ?? 'Wallpaper Clip'}`}
                  onError={() => setFailedIndex(clipIndex)}
                  className="h-full w-full object-cover"
                />
              </motion.div>
            ) : (
              <motion.div
                key="placeholder"
                initial={{ opacity: 0 }}
                animate={{ opacity: 1 }}
                exit={{ opacity: 0 }}
                transition={{ duration: reduceMotion ? 0 : 0.25 }}
                className="absolute inset-0 flex flex-col items-center justify-center gap-2 bg-[radial-gradient(circle_at_50%_35%,#1b2433,#090b0e_70%)] px-6 text-center"
              >
                <svg
                  aria-hidden="true"
                  viewBox="0 0 24 24"
                  className="h-7 w-7 text-ink-600"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.5"
                >
                  <rect x="2.5" y="4" width="19" height="12.5" rx="2.5" />
                  <path d="M8 20.5h8M12 16.5v4" strokeLinecap="round" />
                </svg>
                <p className="text-[11px] leading-relaxed text-ink-400">
                  {failedIndex === clipIndex
                    ? 'Preview unavailable in this browser.'
                    : 'No Wallpaper Clip playing.'}
                </p>
              </motion.div>
            )}
          </AnimatePresence>

          <div
            aria-hidden="true"
            className="pointer-events-none absolute inset-0 bg-[linear-gradient(125deg,rgba(255,255,255,0.07),transparent_28%,transparent_72%,rgba(0,0,0,0.16))]"
          />
          <div
            aria-hidden="true"
            className="pointer-events-none absolute inset-0 rounded-[12px] shadow-[inset_0_0_28px_rgba(0,0,0,0.55)]"
          />
        </div>

        <div className="flex h-6 items-center justify-center">
          <span className="h-1 w-1 rounded-full bg-ok-400/80 shadow-[0_0_8px_rgba(74,222,128,0.75)]" />
        </div>
      </div>

      <div className="mx-auto h-4 w-11 rounded-b-[5px] border-x border-white/[0.05] bg-gradient-to-b from-[#1c1e22] to-[#141619]" />
      <div className="mx-auto h-2 w-28 rounded-full border border-white/[0.06] bg-gradient-to-b from-[#25282d] to-[#111214] shadow-[0_10px_22px_-10px_rgba(0,0,0,0.95)]" />
    </div>
  );
}