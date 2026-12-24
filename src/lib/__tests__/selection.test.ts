import { describe, expect, it } from "vitest";
import type { CacheItem, DuplicateGroup } from "../../types";
import {
  allSelectableIds,
  applyKeepOverrides,
  buildDuplicateDeletion,
  categoryOptions,
  filterCacheItems,
  selectableIds,
  toggleId,
  toggleMany,
} from "../selection";

function group(
  id: string,
  files: Array<{ id: string; keep?: boolean; path?: string }>,
): DuplicateGroup {
  return {
    id,
    size: 100,
    wastedBytes: 200,
    totalFiles: files.length,
    files: files.map((file) => ({
      id: file.id,
      path: file.path ?? `/tmp/${file.id}`,
      name: `${file.id}.bin`,
      size: 100,
      modifiedMs: null,
      isKeep: Boolean(file.keep),
    })),
  };
}

function item(
  id: string,
  overrides: Partial<CacheItem> = {},
): CacheItem {
  return {
    id,
    path: `/Users/test/Library/Caches/${id}`,
    name: id,
    size: 1024,
    fileCount: 1,
    category: "应用缓存",
    safetyTier: "safe",
    isDir: true,
    lastModified: null,
    reason: "测试",
    ...overrides,
  };
}

describe("toggleId", () => {
  it("adds and removes without mutating the original set", () => {
    const original = new Set(["a"]);
    const added = toggleId(original, "b");
    expect(added).toEqual(new Set(["a", "b"]));
    expect(original).toEqual(new Set(["a"]));

    const removed = toggleId(original, "a");
    expect(removed).toEqual(new Set());
    expect(original).toEqual(new Set(["a"]));
  });
});

describe("toggleMany", () => {
  it("selects all ids when some are missing, then clears them", () => {
    const partial = new Set(["a"]);
    const all = toggleMany(partial, ["a", "b", "c"]);
    expect(all).toEqual(new Set(["a", "b", "c"]));

    const cleared = toggleMany(all, ["a", "b", "c"]);
    expect(cleared).toEqual(new Set());
  });

  it("returns the same set for an empty id list", () => {
    const current = new Set(["a"]);
    expect(toggleMany(current, [])).toBe(current);
  });
});

describe("applyKeepOverrides", () => {
  const groups = [group("g1", [{ id: "a", keep: true }, { id: "b" }, { id: "c" }])];

  it("switches the keep file and clears the old keep flag", () => {
    const result = applyKeepOverrides(groups, { g1: "b" });
    expect(result[0].files.map((file) => [file.id, file.isKeep])).toEqual([
      ["a", false],
      ["b", true],
      ["c", false],
    ]);
    // 原始分组不被修改
    expect(groups[0].files[0].isKeep).toBe(true);
  });

  it("falls back to the original keep file when override id is unknown", () => {
    const result = applyKeepOverrides(groups, { g1: "missing" });
    expect(result[0].files.find((file) => file.isKeep)?.id).toBe("a");
  });

  it("falls back to the first file when the group has no keep flag", () => {
    const result = applyKeepOverrides(
      [group("g2", [{ id: "x" }, { id: "y" }])],
      {},
    );
    expect(result[0].files.find((file) => file.isKeep)?.id).toBe("x");
  });
});

describe("duplicate selection helpers", () => {
  const groups = [
    group("g1", [{ id: "a", keep: true }, { id: "b" }, { id: "c" }]),
    group("g2", [{ id: "d" }, { id: "e", keep: true }]),
  ];

  it("lists only non-keep files as selectable", () => {
    expect(selectableIds(groups[0])).toEqual(["b", "c"]);
    expect(allSelectableIds(groups)).toEqual(["b", "c", "d"]);
  });

  it("builds deletion groups using the current keep path", () => {
    const displayed = applyKeepOverrides(groups, { g1: "b" });
    const selected = new Set(["a", "b"]);
    const deletion = buildDuplicateDeletion(displayed, selected);
    // 用户选中了 a（旧保留项）和 b（新保留项）：b 是保留项被忽略，a 作为副本删除
    expect(deletion).toEqual([
      {
        id: "g1",
        keepPath: "/tmp/b",
        deletePaths: ["/tmp/a"],
      },
    ]);
  });

  it("omits groups with no selected copies", () => {
    expect(buildDuplicateDeletion(groups, new Set(["e"]))).toEqual([]);
  });
});

describe("cache list helpers", () => {
  const items = [
    item("Chrome", { category: "应用缓存" }),
    item("npm", {
      category: "包管理器缓存",
      path: "/Users/test/.npm/_cacache",
      name: "npm-cache",
    }),
    item("temp-a", { category: "临时文件" }),
  ];

  it("returns unique sorted categories", () => {
    expect(categoryOptions(items)).toEqual(["临时文件", "包管理器缓存", "应用缓存"]);
  });

  it("filters by keyword across name, path and category ignoring case", () => {
    expect(filterCacheItems(items, "CHROME", "all").map((i) => i.id)).toEqual([
      "Chrome",
    ]);
    expect(filterCacheItems(items, "_cacache", "all").map((i) => i.id)).toEqual([
      "npm",
    ]);
    expect(
      filterCacheItems(items, "管理器", "all").map((i) => i.id),
    ).toEqual(["npm"]);
  });

  it("filters by category and combines with keyword", () => {
    expect(filterCacheItems(items, "", "临时文件").map((i) => i.id)).toEqual([
      "temp-a",
    ]);
    expect(filterCacheItems(items, "npm", "临时文件")).toEqual([]);
  });
});