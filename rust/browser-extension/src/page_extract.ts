import type { RawPageItem } from "./collector.ts";

export interface PageExtractPayload {
  pageUrl: string;
  pageTitle: string;
  items: RawPageItem[];
}

export function extractDomLinks(scope: "page" | "selection"): PageExtractPayload {
  const items: RawPageItem[] = [];
  const limit = 1000;

  const pushItem = (
    url: string | null | undefined,
    tag: RawPageItem["tag"],
    text?: string | null,
    filename?: string | null
  ): void => {
    if (!url || items.length >= limit) {
      return;
    }
    items.push({
      url,
      tag,
      text: text?.trim() || undefined,
      filename: filename?.trim() || undefined,
    });
  };

  const scanRoot = (root: Document | DocumentFragment): void => {
    for (const anchor of root.querySelectorAll("a[href]")) {
      const el = anchor as HTMLAnchorElement;
      pushItem(el.getAttribute("href"), "a", el.textContent, el.getAttribute("download"));
    }
    for (const img of root.querySelectorAll("img[src]")) {
      const el = img as HTMLImageElement;
      pushItem(el.getAttribute("src"), "img", el.getAttribute("alt"));
    }
    for (const video of root.querySelectorAll("video[src]")) {
      const el = video as HTMLVideoElement;
      pushItem(el.getAttribute("src"), "video", el.getAttribute("title"));
    }
    for (const audio of root.querySelectorAll("audio[src]")) {
      const el = audio as HTMLAudioElement;
      pushItem(el.getAttribute("src"), "audio", el.getAttribute("title"));
    }
    for (const source of root.querySelectorAll("video source[src], audio source[src]")) {
      const el = source as HTMLSourceElement;
      pushItem(el.getAttribute("src"), "source");
    }
  };

  if (scope === "selection") {
    const selection = globalThis.getSelection?.();
    if (selection && selection.rangeCount > 0) {
      for (let i = 0; i < selection.rangeCount; i += 1) {
        const range = selection.getRangeAt(i);
        scanRoot(range.cloneContents());
      }
      const selectedText = selection.toString();
      const urlMatches = selectedText.match(/https?:\/\/[^\s"'<>]+/g) ?? [];
      for (const match of urlMatches) {
        pushItem(match, "a", match);
      }
    }
  } else {
    scanRoot(document);
  }

  return {
    pageUrl: globalThis.location?.href ?? "",
    pageTitle: document.title ?? "",
    items,
  };
}
