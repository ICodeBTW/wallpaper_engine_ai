export type FitMode = 'cover';

export interface EngineConfiguration {
  clip_dir: string | null;
  clip: string | null;
  mute: boolean;
  fit_mode: FitMode;
  change_frequency: number;
}

export interface EngineStatus {
  playable_clip_count: number;
  skipped_files: string[];
  current_clip: string | null;
}

export interface ClipInfo {
  index: number;
  name: string;
  path: string;
}

export interface DirectoryEntry {
  name: string;
  path: string;
}

export interface DirectoryListing {
  path: string;
  parent: string | null;
  directories: DirectoryEntry[];
}

export interface SystemInfo {
  host: {
    distro: string;
    kernel: string;
    arch: string;
  };
  session: {
    desktop: string;
    compositor: string;
    surface_layer: string;
    has_drawback: boolean;
    note: string;
  };
  performance: {
    fps: number;
    cpu_percent: number;
    rss_bytes: number;
    threads: number;
  };
}

export const token = new URLSearchParams(window.location.search).get('token') ?? '';

export function tokenizedUrl(path: string): string {
  const url = new URL(path, window.location.origin);
  url.searchParams.set('token', token);
  return url.toString();
}

export async function api<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await fetch(tokenizedUrl(path), { cache: 'no-store', ...init });
  const data = (await response.json().catch(() => ({}))) as Record<string, unknown>;
  if (!response.ok) {
    const error = typeof data.error === 'string' ? data.error : `HTTP ${response.status}`;
    throw new Error(error);
  }
  return data as T;
}

export function mediaUrl(index: number, version?: string): string {
  const url = new URL(`/api/clips/${index}/media`, window.location.origin);
  url.searchParams.set('token', token);
  if (version) url.searchParams.set('v', version);
  return url.toString();
}

export function findClip(clips: ClipInfo[], path: string | null): ClipInfo | undefined {
  return path ? clips.find((clip) => clip.path === path) : undefined;
}

export function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}