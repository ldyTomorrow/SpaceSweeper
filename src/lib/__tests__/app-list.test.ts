import { describe, expect, it } from "vitest";
import type { InstalledApp } from "../../types";
import {
  filterAndSortApps,
  isAppFilterKey,
  isAppSortKey,
} from "../app-list";

function app(partial: Partial<InstalledApp> & { name: string }): InstalledApp {
  return {
    id: partial.path ?? `/Applications/${partial.name}.app`,
    path: `/Applications/${partial.name}.app`,
    localizedName: null,
    bundleId: null,
    version: null,
    size: 0,
    modifiedMs: null,
    isSystem: false,
    deletable: true,
    reason: "",
    ...partial,
  };
}

const sample = [
  app({
    name: "Safari",
    localizedName: "Safari浏览器",
    bundleId: "com.apple.Safari",
    size: 300,
    modifiedMs: 10,
    isSystem: true,
    deletable: false,
  }),
  app({
    name: "WeChat",
    localizedName: "微信",
    bundleId: "com.tencent.xinWeChat",
    size: 900,
    modifiedMs: 30,
  }),
  app({
    name: "Notes",
    localizedName: "备忘录",
    bundleId: "com.apple.Notes",
    size: 500,
    modifiedMs: 20,
    isSystem: true,
    deletable: false,
  }),
];

describe("filterAndSortApps", () => {
  it("sorts by size descending by default", () => {
    expect(filterAndSortApps(sample).map((item) => item.name)).toEqual([
      "WeChat",
      "Notes",
      "Safari",
    ]);
  });

  it("sorts by display name and by modified time", () => {
    // 中文环境按拼音排序：备忘录、微信，英文应用名排在中文之后。
    expect(filterAndSortApps(sample, { sort: "name" }).map((item) => item.name)).toEqual([
      "Notes",
      "WeChat",
      "Safari",
    ]);
    expect(
      filterAndSortApps(sample, { sort: "modified" }).map((item) => item.name),
    ).toEqual(["WeChat", "Notes", "Safari"]);
  });

  it("filters by deletable and system state", () => {
    expect(
      filterAndSortApps(sample, { filter: "deletable" }).map((item) => item.name),
    ).toEqual(["WeChat"]);
    expect(
      filterAndSortApps(sample, { filter: "system" }).map((item) => item.name),
    ).toEqual(["Notes", "Safari"]);
  });

  it("matches Chinese name, English name, bundle id and path", () => {
    expect(filterAndSortApps(sample, { search: "微信" }).map((item) => item.name)).toEqual([
      "WeChat",
    ]);
    expect(filterAndSortApps(sample, { search: "notes" }).map((item) => item.name)).toEqual([
      "Notes",
    ]);
    expect(
      filterAndSortApps(sample, { search: "com.tencent" }).map((item) => item.name),
    ).toEqual(["WeChat"]);
    expect(
      filterAndSortApps(sample, { search: "safari.app" }).map((item) => item.name),
    ).toEqual(["Safari"]);
    expect(filterAndSortApps(sample, { search: "不存在" })).toEqual([]);
  });

  it("validates persisted sort and filter values", () => {
    expect(isAppSortKey("size")).toBe(true);
    expect(isAppSortKey("unknown")).toBe(false);
    expect(isAppFilterKey("deletable")).toBe(true);
    expect(isAppFilterKey(3)).toBe(false);
  });
});