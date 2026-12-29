import { findClip, type ClipInfo, type EngineStatus } from '../api';
import { MonitorPreview } from './MonitorPreview';
import { CARD, SectionTitle } from './ui';

function basename(path: string | null): string {
  if (!path) return '';
  return path.split('/').filter(Boolean).pop() ?? path;
}

interface PreviewCardProps {
  status: EngineStatus | null;
  clips: ClipInfo[];
}

export function PreviewCard({ status, clips }: PreviewCardProps) {
  const currentClip = findClip(clips, status?.current_clip ?? null);
  const currentClipName = currentClip?.name ?? basename(status?.current_clip ?? null);

  return (
    <section className={`${CARD} flex h-full flex-col p-5 sm:p-6`}>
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
          <p className="truncate text-sm text-ink-200" title={status?.current_clip ?? undefined}>
            {currentClipName || 'No Wallpaper Clip playing'}
          </p>
        </div>
        <span className="shrink-0 text-[11px] text-ink-500">
          {status?.playable_clip_count ?? 0}{' '}
          {(status?.playable_clip_count ?? 0) === 1 ? 'clip' : 'clips'}
        </span>
      </div>
    </section>
  );
}
