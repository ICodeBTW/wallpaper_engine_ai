import type { ReactNode } from 'react';

export const CARD =
  'rounded-2xl border border-white/[0.07] bg-ink-900/75 shadow-[0_18px_45px_-30px_rgba(0,0,0,0.9),inset_0_1px_0_rgba(255,255,255,0.04)] backdrop-blur-sm';
export const CONTROL =
  'h-10 w-full rounded-lg border border-white/[0.08] bg-ink-850/90 px-3 text-sm text-ink-100 outline-none transition-colors duration-150 placeholder:text-ink-500 hover:border-white/[0.14] focus:border-accent-400/60 focus:ring-2 focus:ring-accent-400/20 motion-reduce:transition-none';

export function SectionTitle({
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

export function FolderGlyph({ className = 'h-3.5 w-3.5 text-ink-400' }: { className?: string }) {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 16 16"
      className={className}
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

export function ChevronGlyph() {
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

export function InfoRow({ label, value, mono = false }: { label: string; value: string; mono?: boolean }) {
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

export function PerformanceTile({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-xl border border-white/[0.06] bg-ink-850/55 px-3 py-2.5">
      <p className="text-[10px] font-medium uppercase tracking-[0.14em] text-ink-500">{label}</p>
      <p className="mt-1 truncate text-sm font-medium tabular-nums text-ink-100">{value}</p>
    </div>
  );
}