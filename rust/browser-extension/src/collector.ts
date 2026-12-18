import { MAX_ITEMS_PER_REQUEST, validateHttpUrl } from "./protocol.ts";

export type ItemCategory = "link" | "image" | "media" | "provider";

export interface RawPageItem {
  url: string;
  tag: "a" | "img" | "video" | "audio" | "source";
  text?: string;
  filename?: string;
}

export interface CollectedItem {
  url: string;
  host: string;
  extension: string;
  category: ItemCategory;
  label: string;
  filename?: string;
}

export interface CollectionFilter {
  query?: string;
  category?: "all" | ItemCategory;
  host?: string;
  extension?: string;
}

export interface CollectionSnapshot {
  pageUrl: string;
  pageTitle: string;
  scope: "page" | "selection";
  items: CollectedItem[];
  rejectedCount: number;
  duplicateCount: number;
}

const MEDIA_EXTENSIONS = new Set([
  "mp4",
  "mkv",
  "webm",
  "mov",
  "avi",
  "m4v",
  "mp3",
  "flac",
  "ogg",
  "opus",
  "m4a",
  "wav",
  "aac",
  "m3u8",
]);

const IMAGE_EXTENSIONS = new Set([
  "png",
  "jpg",
  "jpeg",
  "webp",
  "gif",
  "avif",
  "svg",
  "bmp",
]);

export function isSupportedProviderHost(hostname: string): boolean {
  const lower = hostname.toLowerCase();
  if (lower === "gofile.io" || lower.endsWith(".gofile.io")) {
    return true;
  }
  return (
    lower === "bunkr.si" ||
    lower === "bunkr.sk" ||
    lower === "bunkr.cr" ||
    lower === "bunkr.ph" ||
    lower === "bunkr.black" ||
    lower === "bunkr.cat" ||
    lower === "bunkr.media" ||
    lower.endsWith(".bunkr.si") ||
    lower.endsWith(".bunkr.sk") ||
    lower.endsWith(".bunkr.cr") ||
    lower.endsWith(".bunkr.ph")
  );
}

export function extractExtension(url: URL): string {
  const segment = url.pathname.split("/").pop() ?? "";
  const dot = segment.lastIndexOf(".");
  if (dot <= 0 || dot === segment.length - 1) {
    return "";
  }
  const ext = segment.slice(dot + 1).toLowerCase();
  return /^[a-z0-9]{1,8}$/.test(ext) ? ext : "";
}

export function classifyItem(raw: RawPageItem, parsed: URL, ext: string): ItemCategory {
  if (isSupportedProviderHost(parsed.hostname)) {
    return "provider";
  }
  if (raw.tag === "video" || raw.tag === "audio" || raw.tag === "source" || MEDIA_EXTENSIONS.has(ext)) {
    return "media";
  }
  if (raw.tag === "img" || IMAGE_EXTENSIONS.has(ext)) {
    return "image";
  }
  return "link";
}

export function buildCollectionSnapshot(
  rawItems: RawPageItem[],
  pageUrl: string,
  pageTitle: string,
  scope: "page" | "selection"
): CollectionSnapshot {
  const normalizedBase = validateHttpUrl(pageUrl) ?? undefined;
  const seen = new Set<string>();
  const items: CollectedItem[] = [];
  let rejectedCount = 0;
  let duplicateCount = 0;

  for (const raw of rawItems) {
    if (items.length >= MAX_ITEMS_PER_REQUEST) {
      break;
    }
    const normalized = validateHttpUrl(raw.url, normalizedBase);
    if (!normalized) {
      rejectedCount += 1;
      continue;
    }
    if (seen.has(normalized)) {
      duplicateCount += 1;
      continue;
    }
    seen.add(normalized);
    const parsed = new URL(normalized);
    const extension = extractExtension(parsed);
    const category = classifyItem(raw, parsed, extension);
    const fallbackName = parsed.pathname.split("/").filter(Boolean).pop() ?? parsed.hostname;
    const label = (raw.text?.trim() || raw.filename?.trim() || fallbackName).slice(0, 140);
    items.push({
      url: normalized,
      host: parsed.hostname.toLowerCase(),
      extension,
      category,
      label,
      filename: raw.filename?.trim() || undefined,
    });
  }

  return {
    pageUrl: normalizedBase ?? "",
    pageTitle: pageTitle.trim().slice(0, 160),
    scope,
    items,
    rejectedCount,
    duplicateCount,
  };
}

export function filterCollectedItems(
  items: CollectedItem[],
  filter: CollectionFilter
): CollectedItem[] {
  const query = filter.query?.trim().toLowerCase() ?? "";
  const category = filter.category ?? "all";
  const host = filter.host?.trim().toLowerCase() ?? "";
  const extension = filter.extension?.trim().toLowerCase().replace(/^\./, "") ?? "";

  return items.filter((item) => {
    if (category !== "all" && item.category !== category) {
      return false;
    }
    if (host && item.host !== host) {
      return false;
    }
    if (extension && item.extension !== extension) {
      return false;
    }
    if (
      query &&
      !item.url.toLowerCase().includes(query) &&
      !item.label.toLowerCase().includes(query)
    ) {
      return false;
    }
    return true;
  });
}

export function listUniqueHosts(items: CollectedItem[]): string[] {
  return Array.from(new Set(items.map((item) => item.host))).sort();
}
