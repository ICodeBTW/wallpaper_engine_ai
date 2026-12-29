import type { SystemInfo } from '../api';
import { CARD, InfoRow, PerformanceTile, SectionTitle } from './ui';

function formatBytes(bytes: number): string {
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(2)} GB`;
  return `${Math.round(bytes / 1024 ** 2)} MB`;
}

interface SystemCardProps {
  system: SystemInfo | null;
  liveError: string | null;
}

export function SystemCard({ system, liveError }: SystemCardProps) {
  return (
    <section className={`${CARD} h-full p-5 sm:p-6`}>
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
            <PerformanceTile label="CPU" value={`${system.performance.cpu_percent.toFixed(1)}%`} />
            <PerformanceTile label="Memory" value={formatBytes(system.performance.rss_bytes)} />
            <PerformanceTile label="Threads" value={String(system.performance.threads)} />
          </div>
        </div>
      ) : (
        <p className="mt-5 text-sm text-ink-500">{liveError ?? 'Reading system info…'}</p>
      )}
    </section>
  );
}
