import { useCallback, useEffect, useState } from 'react';
import { AnimatePresence, motion, useReducedMotion } from 'motion/react';
import { api, errorMessage, type DirectoryListing } from '../api';

interface FolderBrowserProps {
  open: boolean;
  initialPath: string;
  onClose: () => void;
  onUse: (path: string) => void;
}

export function FolderBrowser({ open, initialPath, onClose, onUse }: FolderBrowserProps) {
  const reduceMotion = useReducedMotion();
  const [listing, setListing] = useState<DirectoryListing | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const loadDirectories = useCallback(async (path?: string) => {
    setLoading(true);
    setError(null);
    try {
      const query = path ? `?path=${encodeURIComponent(path)}` : '';
      const result = await api<DirectoryListing>(`/api/fs${query}`);
      setListing(result);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (!open) {
      setListing(null);
      setError(null);
      setLoading(false);
      return;
    }
    void loadDirectories(initialPath || undefined);
  }, [open, initialPath, loadDirectories]);

  return (
    <AnimatePresence initial={false}>
      {open && (
        <motion.div
          key="folder-browser"
          initial={{ height: 0, opacity: 0 }}
          animate={{ height: 'auto', opacity: 1 }}
          exit={{ height: 0, opacity: 0 }}
          transition={
            reduceMotion
              ? { duration: 0.12 }
              : { type: 'spring', stiffness: 330, damping: 34, mass: 0.7 }
          }
          className="overflow-hidden"
        >
          <div
            role="region"
            aria-label="Clip Folder browser"
            className="mt-3 rounded-xl border border-white/[0.07] bg-ink-850/85 shadow-[inset_0_1px_0_rgba(255,255,255,0.03)]"
          >
            <div className="flex items-center justify-between gap-3 border-b border-white/[0.06] px-3.5 py-2.5">
              <div className="min-w-0">
                <p className="text-[10px] font-medium uppercase tracking-[0.18em] text-ink-500">
                  Clip Folder
                </p>
                <p className="truncate font-mono text-xs text-ink-300" title={listing?.path}>
                  {listing?.path ?? initialPath ?? '—'}
                </p>
              </div>
              <button
                type="button"
                onClick={onClose}
                aria-label="Close folder browser"
                className="rounded-md px-2 py-1 text-xs text-ink-400 transition-colors duration-150 hover:bg-white/[0.05] hover:text-ink-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-400/60"
              >
                Close
              </button>
            </div>

            <div className="scrollbar-subtle max-h-56 overflow-y-auto px-1.5 py-1.5">
              {loading && (
                <p className="px-2.5 py-3 text-xs text-ink-400">Reading folders…</p>
              )}
              {!loading && error && (
                <p className="px-2.5 py-3 text-xs text-danger-400" role="alert">
                  {error}
                </p>
              )}
              {!loading && !error && listing && (
                <ul className="space-y-0.5">
                  {listing.parent && (
                    <li>
                      <button
                        type="button"
                        onClick={() => void loadDirectories(listing.parent ?? undefined)}
                        className="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs text-ink-300 transition-colors duration-150 hover:bg-white/[0.05] hover:text-ink-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-400/60"
                      >
                        <span aria-hidden="true" className="text-ink-500">
                          ↑
                        </span>
                        <span>Parent folder</span>
                      </button>
                    </li>
                  )}
                  {listing.directories.map((directory) => (
                    <li key={directory.path}>
                      <button
                        type="button"
                        onClick={() => void loadDirectories(directory.path)}
                        className="group flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs text-ink-200 transition-colors duration-150 hover:bg-white/[0.05] hover:text-ink-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-400/60"
                      >
                        <svg
                          aria-hidden="true"
                          viewBox="0 0 16 16"
                          className="h-3.5 w-3.5 shrink-0 text-ink-500 transition-colors duration-150 group-hover:text-accent-400"
                          fill="none"
                          stroke="currentColor"
                          strokeWidth="1.4"
                        >
                          <path
                            d="M1.8 4.2c0-.66.54-1.2 1.2-1.2h3l1.3 1.5h5.7c.66 0 1.2.54 1.2 1.2v6.1c0 .66-.54 1.2-1.2 1.2H3c-.66 0-1.2-.54-1.2-1.2V4.2Z"
                            strokeLinejoin="round"
                          />
                        </svg>
                        <span className="truncate">{directory.name}</span>
                      </button>
                    </li>
                  ))}
                  {listing.directories.length === 0 && (
                    <li className="px-2.5 py-3 text-xs text-ink-500">
                      No subfolders here.
                    </li>
                  )}
                </ul>
              )}
            </div>

            <div className="flex items-center justify-between gap-3 border-t border-white/[0.06] px-3.5 py-2.5">
              <p className="truncate text-[11px] text-ink-500">
                Pick the folder that holds your Wallpaper Clips.
              </p>
              <button
                type="button"
                disabled={!listing || loading}
                onClick={() => {
                  if (listing) onUse(listing.path);
                }}
                className="shrink-0 rounded-lg bg-accent-500 px-3 py-1.5 text-xs font-medium text-ink-950 shadow-[inset_0_1px_0_rgba(255,255,255,0.25)] transition-all duration-150 hover:bg-accent-400 active:scale-[0.98] disabled:cursor-not-allowed disabled:opacity-40 motion-reduce:transition-none"
              >
                Use This Folder
              </button>
            </div>
          </div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}