import type { InstalledApp } from "../types";
import { appDisplayName } from "./format";

export type AppSortKey = "size" | "name" | "modified";
export type AppFilterKey = "all" | "deletable" | "system";

export const APP_SORT_OPTIONS: ReadonlyArray<{
  value: AppSortKey;
  label: string;
}> = [
  { value: "size", label: "大小（从大到小）" },
  { value: "name", label: "名称" },
  { value: "modified", label: "最近修改在前" },
];

export const APP_FILTER_OPTIONS: ReadonlyArray<{
  value: AppFilterKey;
  label: string;
}> = [
  { value: "all", label: "全部" },
  { value: "deletable", label: "可卸载" },
  { value: "system", label: "系统" },
];

export function isAppSortKey(value: unknown): value is AppSortKey {
  return value === "size" || value === "name" || value === "modified";
}

export function isAppFilterKey(value: unknown): value is AppFilterKey {
  return value === "all" || value === "deletable" || value === "system";
}

/** 搜索同时匹配中文名、英文名、Bundle ID 与应用路径。 */
export function matchesAppQuery(app: InstalledApp, keyword: string): boolean {
  const needle = keyword.trim().toLowerCase();
  if (!needle) return true;
  return (
    app.name.toLowerCase().includes(needle) ||
    (app.localizedName ?? "").toLowerCase().includes(needle) ||
    (app.bundleId ?? "").toLowerCase().includes(needle) ||
    app.path.toLowerCase().includes(needle)
  );
}

export interface AppListOptions {
  search?: string;
  filter?: AppFilterKey;
  sort?: AppSortKey;
}

/** 过滤并排序应用列表；不修改传入的数组。 */
export function filterAndSortApps(
  apps: InstalledApp[],
  options: AppListOptions = {},
): InstalledApp[] {
  const { search = "", filter = "all", sort = "size" } = options;
  const collator = new Intl.Collator("zh-Hans-CN", {
    numeric: true,
    sensitivity: "base",
  });

  const filtered = apps.filter((app) => {
    if (filter === "deletable" && !app.deletable) return false;
    if (filter === "system" && !app.isSystem) return false;
    return matchesAppQuery(app, search);
  });

  const byName = (left: InstalledApp, right: InstalledApp) =>
    collator.compare(appDisplayName(left), appDisplayName(right)) ||
    left.name.localeCompare(right.name);

  return [...filtered].sort((left, right) => {
    switch (sort) {
      case "name":
        return (
          byName(left, right) ||
          right.size - left.size ||
          left.path.localeCompare(right.path)
        );
      case "modified": {
        const leftTime = left.modifiedMs ?? -1;
        const rightTime = right.modifiedMs ?? -1;
        return (
          rightTime - leftTime ||
          right.size - left.size ||
          byName(left, right) ||
          left.path.localeCompare(right.path)
        );
      }
      default:
        return (
          right.size - left.size ||
          byName(left, right) ||
          left.path.localeCompare(right.path)
        );
    }
  });
}