export type FilterForm = { extensions: string; minSize: string; maxSize: string; from: string; through: string };
export const EMPTY_FILTERS: FilterForm = { extensions: "", minSize: "", maxSize: "", from: "", through: "" };

function bytes(text: string): number | null {
  if (!text.trim()) return null;
  if (!/^\d+$/.test(text) || !Number.isSafeInteger(Number(text) * 1024)) {
    throw new Error("Sizes must be nonnegative whole KiB within the supported range.");
  }
  return Number(text) * 1024;
}

function localDay(text: string, next: boolean): number | null {
  if (!text) return null;
  if (!/^\d{4}-\d{2}-\d{2}$/.test(text)) throw new Error("Enter a valid calendar date.");
  const [y, m, d] = text.split("-").map(Number);
  const date = new Date(0);
  date.setFullYear(y, m - 1, d);
  date.setHours(0, 0, 0, 0);
  if (date.getFullYear() !== y || date.getMonth() !== m - 1 || date.getDate() !== d) throw new Error("Enter a valid calendar date.");
  // Advance the calendar, not a fixed 24 hours: a local day can cross DST.
  if (next) date.setDate(date.getDate() + 1);
  return Math.floor(date.getTime() / 1000);
}

export function activeFilters(f: FilterForm, folders: boolean): number {
  return [f.from, f.through, ...(!folders ? [f.extensions, f.minSize, f.maxSize] : [])].filter(x => x.trim() !== "").length;
}

export function buildFilters(f: FilterForm, folders: boolean) {
  const extensions = folders ? "" : f.extensions.trim();
  const parts = extensions.split(",");
  if (extensions && (extensions.length > 256 || parts.length > 12 || parts.some(s => !/^\.?[a-z0-9_+-]{1,24}$/i.test(s.trim()))))
    throw new Error("Use up to 12 comma-separated final extensions, such as pdf, jpg.");
  const minBytes = folders ? null : bytes(f.minSize);
  const maxBytes = folders ? null : bytes(f.maxSize);
  if (minBytes !== null && maxBytes !== null && minBytes > maxBytes) throw new Error("Minimum size exceeds maximum size.");
  const from = localDay(f.from, false);
  const before = localDay(f.through, true);
  if (from !== null && before !== null && before <= from) throw new Error("Modified-through must not be earlier than modified-from.");
  return { extensions, minBytes, maxBytes, from, before };
}
