import { describe, expect, it } from "vitest";
import type { SpaceNode } from "../../types";
import { displayHomePath, formatAge, formatBytes, formatCount, toErrorMessage, appDisplayName, appSecondaryName } from "../format";

describe("formatBytes", () => {
  it("handles zero, invalid and negative values", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(-10)).toBe("0 B");
    expect(formatBytes(Number.NaN)).toBe("0 B");
  });

  it("formats common byte sizes", () => {
    expect(formatBytes(1)).toBe("1 B");
    expect(formatBytes(1024)).toBe("1.0 KB");
    expect(formatBytes(10 * 1024 * 1024)).toBe("10.0 MB");
    expect(formatBytes(2 * 1024 ** 3)).toBe("2.0 GB");
    expect(formatBytes(512 * 1024 ** 3)).toBe("512 GB");
  });
});

describe("format helpers", () => {
  it("abbreviates the current user's home directory", () => {
    expect(displayHomePath("/Users/alice/Library/Caches")).toBe(
      "~/Library/Caches",
    );
    expect(displayHomePath("/Volumes/Data")).toBe("/Volumes/Data");
  });

  it("formats counts and ages", () => {
    expect(formatCount(12345)).toBe("12,345");
    expect(formatAge(0)).toBe("今天");
    expect(formatAge(5)).toBe("5 天");
    expect(formatAge(60)).toBe("2 个月");
    expect(formatAge(365 * 2)).toBe("2.0 年");
  });

  it("extracts messages from unknown errors", () => {
    expect(toErrorMessage("直白错误")).toBe("直白错误");
    expect(toErrorMessage(new Error("boom"))).toBe("boom");
  });

  it("prefers the Chinese app name and keeps the English name as secondary", () => {
    expect(
      appDisplayName({ name: "WeChat", localizedName: "微信" }),
    ).toBe("微信");
    expect(
      appSecondaryName({ name: "WeChat", localizedName: "微信" }),
    ).toBe("WeChat");
    // 没有中文名，或中文名与原名相同：只显示一个名称。
    expect(appDisplayName({ name: "Safari", localizedName: null })).toBe(
      "Safari",
    );
    expect(appSecondaryName({ name: "Safari", localizedName: null })).toBeNull();
    expect(
      appSecondaryName({ name: "微信", localizedName: " 微信 " }),
    ).toBeNull();
    expect(
      appDisplayName({ name: "WeChat", localizedName: "   " }),
    ).toBe("WeChat");
  });
});

describe("layoutTreemap", () => {
  function node(id: string, size: number): SpaceNode {
    return {
      id,
      path: `/tmp/${id}`,
      name: id,
      size,
      fileCount: 1,
      isDir: false,
      safetyTier: null,
      deletable: false,
      reason: "",
      modifiedMs: null,
      hiddenChildren: 0,
      isSynthetic: false,
      children: [],
    };
  }

  it("places positive-size cells inside the canvas without overlap", async () => {
    const { layoutTreemap } = await import("../treemap");
    const cells = layoutTreemap(
      [node("a", 50), node("b", 30), node("c", 20), node("zero", 0)],
      1000,
      440,
    );
    expect(cells.map((cell) => cell.node.id)).toEqual(["a", "b", "c"]);
    for (const cell of cells) {
      expect(cell.x).toBeGreaterThanOrEqual(0);
      expect(cell.y).toBeGreaterThanOrEqual(0);
      expect(cell.x + cell.width).toBeLessThanOrEqual(1000.0001);
      expect(cell.y + cell.height).toBeLessThanOrEqual(440.0001);
      expect(cell.width).toBeGreaterThan(0);
      expect(cell.height).toBeGreaterThan(0);
    }
    const totalArea = cells.reduce(
      (sum, cell) => sum + cell.width * cell.height,
      0,
    );
    expect(totalArea).toBeCloseTo(1000 * 440, 0);
  });

  it("returns no cells for empty or zero-size input", async () => {
    const { layoutTreemap } = await import("../treemap");
    expect(layoutTreemap([], 1000, 440)).toEqual([]);
    expect(layoutTreemap([node("a", 0)], 1000, 440)).toEqual([]);
  });
});