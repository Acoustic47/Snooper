import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import mascot from "./assets/snooper-mascot.png";
import { activeFilters, buildFilters, EMPTY_FILTERS, type FilterForm } from "./filters";

type SearchResult = { name: string; path: string; size: number; modifiedUnix?: number; isDir: boolean };
type SearchProgress = { scanned: number; matched: number };
type SearchSummary = { scanned: number; matched: number; cancelled: boolean; limitReached: boolean };
type Drive = { name: string; path: string };
type ProcessStats = { memoryMb: number; cpuPercent: number; processCount: number; memoryScope: string };
type SortKey = "modified" | "size" | "name";

const formatBytes = (bytes: number) => {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 ** 2) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 ** 3) return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
  return `${(bytes / 1024 ** 3).toFixed(2)} GB`;
};

const SearchIcon = ({ className }: { className?: string }) => (
  <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><circle cx="10.5" cy="10.5" r="6.5" /><path d="m20 20-4.9-4.9" /></svg>
);
const ClockIcon = () => (
  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="8.5" /><path d="M12 7.5V12l3 2" /></svg>
);
const PinIcon = () => (
  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="M6.5 4h11v16L12 16l-5.5 4z" /></svg>
);
const KINDS: { id: string; label: string }[] = [
  { id: "files", label: "Files" }, { id: "folders", label: "Folders" }, { id: "images", label: "Images" },
];

// Fixed-height rows let Snooper mount only the visible slice instead of 5,000 DOM nodes.
const RESULT_ROW_HEIGHT = 44;
const TABLE_HEADER_HEIGHT = 38;
const VIRTUAL_OVERSCAN = 7;

export default function App() {
  const [query, setQuery] = useState("");
  const [root, setRoot] = useState("C:\\");
  const [searchKind, setSearchKind] = useState("files");
  const [filters, setFilters] = useState<FilterForm>(EMPTY_FILTERS);
  const foldersOnly = searchKind === "folders";
  const activeCount = activeFilters(filters, foldersOnly);
  const changeFilter = (key: keyof FilterForm, value: string) => setFilters(previous => ({ ...previous, [key]: value }));
  const [hasCompleted, setHasCompleted] = useState(false);
  const [stats, setStats] = useState<ProcessStats>({
    memoryMb: 0, cpuPercent: 0, processCount: 1, memoryScope: "Waiting for memory sample",
  });
  const [drives, setDrives] = useState<Drive[]>([]);
  const [results, setResults] = useState<SearchResult[]>([]);
  const [progress, setProgress] = useState<SearchProgress>({ scanned: 0, matched: 0 });
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("Ready when you are.");
  const [showSplash, setShowSplash] = useState(true);
  const [sortKey, setSortKey] = useState<SortKey>("modified");
  const [sortDirection, setSortDirection] = useState<"desc" | "asc">("desc");
  const [copiedPath, setCopiedPath] = useState<string | null>(null);
  const resultStoreRef = useRef<SearchResult[]>([]);
  const resultIndexRef = useRef<Map<string, number>>(new Map());
  const resultFlushTimerRef = useRef<number | undefined>(undefined);
  const latestProgressRef = useRef<SearchProgress>({ scanned: 0, matched: 0 });
  const progressFlushTimerRef = useRef<number | undefined>(undefined);
  const flushResultsRef = useRef<() => void>(() => undefined);
  const resultsViewportRef = useRef<HTMLElement | null>(null);
  const [viewport, setViewport] = useState({ scrollTop: 0, height: 480 });

  useEffect(() => {
    const timer = window.setTimeout(() => setShowSplash(false), 1450);
    invoke<Drive[]>("get_available_drives")
      .then((available) => {
        setDrives(available);
        if (available.length && !available.some((drive) => drive.path === root)) {
          setRoot(available[0].path);
        }
      })
      .catch(() => setMessage("Could not load available drives."));
    const refreshStats = () => invoke<ProcessStats>("get_process_stats")
      .then(setStats)
      .catch(() => undefined);
    let statsTimer: number | undefined;
    const syncStatsPolling = () => {
      if (statsTimer !== undefined) window.clearInterval(statsTimer);
      statsTimer = undefined;
      if (document.visibilityState === "visible") {
        refreshStats();
        statsTimer = window.setInterval(refreshStats, 5000);
      }
    };
    syncStatsPolling();
    document.addEventListener("visibilitychange", syncStatsPolling);
    let unlistenProgress: (() => void) | undefined;
    let unlistenResults: (() => void) | undefined;
    let active = true;

    // Publish at most 10 times per second. Rust can stream many small batches;
    // rebuilding/sorting the entire result array for every batch wastes CPU.
    const flushResults = () => {
      if (resultFlushTimerRef.current !== undefined) window.clearTimeout(resultFlushTimerRef.current);
      resultFlushTimerRef.current = undefined;
      setResults(resultStoreRef.current.slice());
    };
    flushResultsRef.current = flushResults;
    const scheduleResultsFlush = () => {
      if (resultFlushTimerRef.current === undefined) {
        resultFlushTimerRef.current = window.setTimeout(flushResults, 100);
      }
    };

    listen<SearchProgress>("search-progress", (event) => {
      latestProgressRef.current = event.payload;
      if (progressFlushTimerRef.current === undefined) {
        progressFlushTimerRef.current = window.setTimeout(() => {
          progressFlushTimerRef.current = undefined;
          setProgress(latestProgressRef.current);
        }, 100);
      }
    }).then((off) => { if (active) unlistenProgress = off; else off(); });
    listen<SearchResult[]>("search-results", (event) => {
      for (const incoming of event.payload) {
        const existingIndex = resultIndexRef.current.get(incoming.path);
        if (existingIndex === undefined) {
          resultIndexRef.current.set(incoming.path, resultStoreRef.current.length);
          resultStoreRef.current.push(incoming);
        } else {
          const previous = resultStoreRef.current[existingIndex];
          // Folder-size updates omit modifiedUnix; retain the metadata date from the first result.
          resultStoreRef.current[existingIndex] = {
            ...previous,
            ...incoming,
            modifiedUnix: incoming.modifiedUnix ?? previous.modifiedUnix,
          };
        }
      }
      scheduleResultsFlush();
    }).then((off) => { if (active) unlistenResults = off; else off(); });
    return () => {
      active = false;
      window.clearTimeout(timer);
      if (statsTimer !== undefined) window.clearInterval(statsTimer);
      if (resultFlushTimerRef.current !== undefined) window.clearTimeout(resultFlushTimerRef.current);
      if (progressFlushTimerRef.current !== undefined) window.clearTimeout(progressFlushTimerRef.current);
      document.removeEventListener("visibilitychange", syncStatsPolling);
      unlistenProgress?.();
      unlistenResults?.();
    };
  }, []);

  useEffect(() => {
    const viewportElement = resultsViewportRef.current;
    if (!viewportElement) return;
    let frame = 0;
    const updateViewport = () => {
      if (frame) window.cancelAnimationFrame(frame);
      frame = window.requestAnimationFrame(() => {
        setViewport({ scrollTop: viewportElement.scrollTop, height: viewportElement.clientHeight });
      });
    };
    const resizeObserver = new ResizeObserver(updateViewport);
    resizeObserver.observe(viewportElement);
    viewportElement.addEventListener("scroll", updateViewport, { passive: true });
    updateViewport();
    return () => {
      if (frame) window.cancelAnimationFrame(frame);
      resizeObserver.disconnect();
      viewportElement.removeEventListener("scroll", updateViewport);
    };
  }, []);

  const resultCount = useMemo(() => results.length.toLocaleString(), [results.length]);
  const sortedResults = useMemo(() => [...results].sort((a, b) => {
    let comparison = 0;
    if (sortKey === "size") comparison = a.size - b.size;
    else if (sortKey === "name") comparison = a.name.localeCompare(b.name, undefined, { sensitivity: "base" });
    else comparison = (a.modifiedUnix ?? 0) - (b.modifiedUnix ?? 0);
    return sortDirection === "asc" ? comparison : -comparison;
  }), [results, sortKey, sortDirection]);
  const firstVisibleIndex = Math.max(
    0,
    Math.floor(Math.max(0, viewport.scrollTop - TABLE_HEADER_HEIGHT) / RESULT_ROW_HEIGHT) - VIRTUAL_OVERSCAN,
  );
  const visibleRowCount = Math.ceil(Math.max(0, viewport.height - TABLE_HEADER_HEIGHT) / RESULT_ROW_HEIGHT)
    + VIRTUAL_OVERSCAN * 2;
  const visibleResults = sortedResults.slice(firstVisibleIndex, firstVisibleIndex + visibleRowCount);
  const formatDate = (unix?: number) => unix != null
    ? new Date(unix * 1000).toLocaleString(undefined, { year: "numeric", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" })
    : "—";

  const toggleSort = (key: SortKey) => {
    if (key === sortKey) setSortDirection((value) => value === "desc" ? "asc" : "desc");
    else { setSortKey(key); setSortDirection(key === "name" ? "asc" : "desc"); }
  };
  const arrow = (key: SortKey) => sortKey === key ? (sortDirection === "desc" ? "↓" : "↑") : "";

  async function runSearch() {
    if (!query.trim() || !root.trim() || busy) return;
    let options: ReturnType<typeof buildFilters>;
    try { options = buildFilters(filters, foldersOnly); }
    catch (e) { setMessage(e instanceof Error ? e.message : "Invalid search filters."); return; }
    setHasCompleted(false);
    setBusy(true);
    if (resultFlushTimerRef.current !== undefined) window.clearTimeout(resultFlushTimerRef.current);
    resultFlushTimerRef.current = undefined;
    resultStoreRef.current.length = 0;
    resultIndexRef.current.clear();
    latestProgressRef.current = { scanned: 0, matched: 0 };
    if (progressFlushTimerRef.current !== undefined) window.clearTimeout(progressFlushTimerRef.current);
    progressFlushTimerRef.current = undefined;
    setResults([]);
    resultsViewportRef.current?.scrollTo({ top: 0 });
    setViewport((current) => ({ ...current, scrollTop: 0 }));
    setProgress({ scanned: 0, matched: 0 });
    setMessage("Searching across folders…");
    try {
      const summary = await invoke<SearchSummary>("search_files", {
        query: query.trim(),
        root: root.trim(),
        searchKind,
        filters: options,
      });
      setHasCompleted(!summary.cancelled);
      flushResultsRef.current();
      latestProgressRef.current = { scanned: summary.scanned, matched: summary.matched };
      if (progressFlushTimerRef.current !== undefined) window.clearTimeout(progressFlushTimerRef.current);
      progressFlushTimerRef.current = undefined;
      setProgress(latestProgressRef.current);
      setMessage(summary.cancelled
        ? `Search stopped. Found ${summary.matched.toLocaleString()} matching items.`
        : `Finished. Found ${summary.matched.toLocaleString()} matching items.${summary.limitReached ? " Result limit reached." : ""}`);
    } catch (error) {
      setMessage(`Search failed: ${String(error)}`);
    } finally {
      // Publish anything still queued when the search command completes.
      flushResultsRef.current();
      setBusy(false);
    }
  }

  async function stopSearch() {
    try {
      await invoke("cancel_search");
      setMessage("Stopping search…");
    } catch (error) {
      setMessage(`Could not stop search: ${String(error)}`);
    }
  }

  async function revealFile(path: string) {
    try {
      await invoke("reveal_in_explorer", { path });
    } catch (error) {
      setMessage(`Could not reveal file: ${String(error)}`);
    }
  }

  return (
    <main className={`app-shell ${busy ? "is-searching" : ""}`}>
      {showSplash && <div className="splash-screen" aria-label="Starting Snooper">
        <div className="splash-glow" />
        <img src={mascot} alt="Snooper, the gray detective dog" />
        <strong>Snooper</strong>
        <span>Finding what matters.</span>
        <div className="splash-loader"><i /></div>
      </div>}
      <aside className="sidebar">
        <div className="brand">
          <img src={mascot} alt="Snooper, the gray detective dog" />
          <div><strong>Snooper</strong><span>Find what matters.</span></div>
        </div>
        <div className="side-label">Workspace</div>
        <button className="nav-item active" title="Search"><SearchIcon /> Search</button>
        <button className="nav-item" disabled title="Recent searches"><ClockIcon /> Recent searches</button>
        <button className="nav-item" disabled title="Saved locations"><PinIcon /> Saved locations</button>
        <div className="sidebar-bottom">
          <div className="status-dot" />
          <div><b>Local search</b><span>Your files stay on this PC</span></div>
        </div>
      </aside>

      <section className="main-panel">
        <header className="topbar">
          <div><span className="eyebrow">File discovery</span><h1>What are we looking for?</h1></div>
          <div className="top-status"><span className="pulse" /> {busy ? "SEARCHING" : "ENGINE READY"}</div>
        </header>

        <section className="search-card">
          <label htmlFor="query">SEARCH TERM</label>
          <div className="query-wrap">
            <SearchIcon className="search-symbol" />
            <input id="query" value={query} onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && runSearch()}
              placeholder="File name, part of a name…" autoFocus />
            <kbd>ENTER ↵</kbd>
          </div>
          <div className="search-bottom">
            <div className="field">
              <label id="kind-label">Search for</label>
              <div className="seg" role="radiogroup" aria-labelledby="kind-label">
                {KINDS.map((kind) => (
                  <button key={kind.id} type="button" role="radio" aria-checked={searchKind === kind.id}
                    className={searchKind === kind.id ? "on" : ""} onClick={() => setSearchKind(kind.id)}>{kind.label}</button>
                ))}
              </div>
            </div>
            <div className="field">
              <label htmlFor="drive">Drive</label>
              <select id="drive" value={drives.some((drive) => drive.path === root) ? root : "custom"}
                onChange={(e) => {
                  if (e.target.value !== "custom") setRoot(e.target.value);
                }}>
                {drives.map((drive) => <option key={drive.path} value={drive.path}>{drive.name}</option>)}
                <option value="custom">Custom folder…</option>
              </select>
            </div>
            <div className="field grow">
              <label htmlFor="folder">Folder path</label>
              <input id="folder" value={root} onChange={(e) => setRoot(e.target.value)}
                placeholder="Enter a folder path, e.g. D:\Media" />
            </div>
            <div className="search-actions">
              {busy && <button className="stop-button" onClick={stopSearch}>Stop search <span>■</span></button>}
              <button className="search-button" onClick={runSearch} disabled={busy || !query.trim() || !root.trim()}>
                Start search <span>→</span>
              </button>
            </div>
          </div>
          <details className="advanced-filters">
            <summary>Advanced filters <span>{activeCount ? `${activeCount} active` : "Optional"}</span></summary>
            <fieldset disabled={busy}>
              <legend className="filter-legend">Narrow this search</legend>
              <div className="filter-grid">
                <label className="field">Extensions<input disabled={foldersOnly} maxLength={256} value={filters.extensions} onChange={e => changeFilter("extensions", e.target.value)} placeholder="pdf, jpg" /></label>
                <label className="field">Min size (KiB)<input disabled={foldersOnly} inputMode="numeric" value={filters.minSize} onChange={e => changeFilter("minSize", e.target.value)} placeholder="No minimum" /></label>
                <label className="field">Max size (KiB)<input disabled={foldersOnly} inputMode="numeric" value={filters.maxSize} onChange={e => changeFilter("maxSize", e.target.value)} placeholder="No maximum" /></label>
                <label className="field">Modified from<input type="date" value={filters.from} onChange={e => changeFilter("from", e.target.value)} /></label>
                <label className="field">Modified through<input type="date" value={filters.through} onChange={e => changeFilter("through", e.target.value)} /></label>
              </div>
              <div className="filter-actions"><small>{foldersOnly ? "Folder searches use dates only; file filters are inactive." : "Sizes are inclusive. Dates use your local calendar."}</small>
                <button type="button" onClick={() => setFilters(EMPTY_FILTERS)}>Clear filters</button>
              </div>
            </fieldset>
          </details>
        </section>

        <section className="results-heading">
          <h2>Results <span>{resultCount}</span></h2>
          <div className="scan-stats"><span>{progress.scanned.toLocaleString()} scanned</span><i /> <span>{progress.matched.toLocaleString()} matches</span></div>
        </section>

        <section className={results.length ? "results-table has-results" : "results-table"} ref={resultsViewportRef}>
          {results.length > 0 && <span className="results-watermark" aria-hidden="true"><img src={mascot} alt="" /></span>}
          <div className="table-head">
            <button className={`th ${sortKey === "name" ? "on" : ""}`} onClick={() => toggleSort("name")}>NAME <i>{arrow("name")}</i></button>
            <span>LOCATION</span>
            <button className={`th right ${sortKey === "size" ? "on" : ""}`} onClick={() => toggleSort("size")}><i>{arrow("size")}</i> SIZE</button>
            <button className={`th ${sortKey === "modified" ? "on" : ""}`} onClick={() => toggleSort("modified")}>MODIFIED <i>{arrow("modified")}</i></button>
            <span />
          </div>
          {results.length === 0 ? (
            <div className="empty-state">
              <img src={mascot} alt="" />
              <strong>{busy ? "Snooper is on the trail…" : hasCompleted ? "No matching items." : "Nothing found. Yet."}</strong>
              <p>{busy ? "Matches will appear here as they are discovered." : hasCompleted ? "Try another name, location, or filter." : "Enter a search term above and let Snooper investigate."}</p>
            </div>
          ) : (
            <div className="results-virtual-body" style={{ height: sortedResults.length * RESULT_ROW_HEIGHT }}>
              {visibleResults.map((item, localIndex) => {
                const absoluteIndex = firstVisibleIndex + localIndex;
                return (
                  <div className="result-row" key={item.path} role="button" tabIndex={0}
                    style={{ top: absoluteIndex * RESULT_ROW_HEIGHT }}
                    aria-setsize={sortedResults.length} aria-posinset={absoluteIndex + 1}
                    onClick={() => revealFile(item.path)}
                    onKeyDown={(event) => { if (event.key === "Enter" || event.key === " ") revealFile(item.path); }}
                    title={`Show ${item.name} in File Explorer`}>
                    <span className="file-name"><span className={`file-icon ${item.isDir ? "dir" : "file"}`} />{item.name}{item.isDir ? <small className="type-tag">FOLDER</small> : null}</span>
                    <span className="file-path" title={item.path}>{item.path}</span>
                    <span className="file-size">{item.isDir && busy && item.size === 0 ? "Calculating…" : formatBytes(item.size)}</span>
                    <span className="file-date">{formatDate(item.modifiedUnix)}</span>
                    <button className={`copy-path ${copiedPath === item.path ? "copied" : ""}`} title="Copy full path" aria-label={`Copy path for ${item.name}`}
                      onClick={async (event) => {
                        event.stopPropagation();
                        try {
                          await navigator.clipboard.writeText(item.path);
                          setCopiedPath(item.path);
                          setMessage(`Copied path: ${item.path}`);
                          window.setTimeout(() => setCopiedPath((current) => current === item.path ? null : current), 1100);
                        } catch {
                          setMessage("Clipboard access failed. Try selecting the path text.");
                        }
                      }}>{copiedPath === item.path ? "Copied ✓" : "Copy path"}</button>
                  </div>
                );
              })}
            </div>
          )}
        </section>
        <footer className="footer">
          <span role="status">{message}</span>
          <span className="resource-stats">
            <span className="memory-summary" title={`${stats.memoryScope}. Private committed memory across sampled Snooper processes.`}>
              <b className="memory-number">{Math.round(stats.memoryMb)} MB</b>
              <span className="memory-caption"><b>APP MEMORY</b><small>{stats.processCount} sampled</small></span>
            </span>
            <i />
            <span title="CPU usage of the Snooper host process">HOST CPU <b>{stats.cpuPercent.toFixed(1)}%</b></span>
          </span>
          <span className="footer-brand"><span>© 2026 Acoustic</span><span>SNOOPER <b>1.1.0</b></span></span>
        </footer>
      </section>
    </main>
  );
}
