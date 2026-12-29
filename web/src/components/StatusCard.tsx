import type { EngineStatus } from '../api';
import { CARD, SectionTitle } from './ui';

export function StatusCard({ status }: { status: EngineStatus | null }) {
  return (
    <section className={`${CARD} h-full p-5 sm:p-6`}>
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
    </section>
  );
}
