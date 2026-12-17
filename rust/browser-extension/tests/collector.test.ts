import assert from "node:assert/strict";
import test from "node:test";
import {
  buildCollectionSnapshot,
  filterCollectedItems,
  listUniqueHosts,
} from "../src/collector.ts";

test("buildCollectionSnapshot deduplicates, classifies, resolves relative URLs, and rejects invalid entries", () => {
  const snapshot = buildCollectionSnapshot(
    [
      { url: "/files/archive.zip", tag: "a", text: "Archive" },
      { url: "https://example.test/files/archive.zip", tag: "a", text: "Duplicate" },
      { url: "https://cdn.example.test/photo.webp", tag: "img", text: "Banner" },
      { url: "https://media.example.test/clip.mp4", tag: "video", text: "Clip" },
      { url: "https://gofile.io/d/abc123", tag: "a", text: "GoFile Share" },
      { url: "https://bunkr.si/a/xyz789", tag: "a", text: "Bunkr Album" },
      { url: "javascript:void(0)", tag: "a", text: "Bad JS" },
      { url: "https://user:secret@example.test/private.bin", tag: "a", text: "Creds" },
    ],
    "https://example.test/gallery/",
    "Gallery Page",
    "page"
  );

  assert.equal(snapshot.items.length, 5);
  assert.equal(snapshot.duplicateCount, 1);
  assert.equal(snapshot.rejectedCount, 2);
  assert.deepEqual(
    snapshot.items.map((item) => item.category),
    ["link", "image", "media", "provider", "provider"]
  );
  assert.deepEqual(listUniqueHosts(snapshot.items), [
    "bunkr.si",
    "cdn.example.test",
    "example.test",
    "gofile.io",
    "media.example.test",
  ]);

  assert.equal(filterCollectedItems(snapshot.items, { category: "provider" }).length, 2);
  assert.equal(filterCollectedItems(snapshot.items, { category: "media" }).length, 1);
  assert.equal(filterCollectedItems(snapshot.items, { query: "archive" }).length, 1);
  assert.equal(filterCollectedItems(snapshot.items, { host: "cdn.example.test" }).length, 1);
  assert.equal(filterCollectedItems(snapshot.items, { extension: "webp" }).length, 1);
});
