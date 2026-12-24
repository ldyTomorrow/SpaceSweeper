import type { CacheItem, DuplicateGroup } from "../types";

/** 切换单个 id 的选中状态，返回新集合（不修改原集合）。 */
export function toggleId(selected: Set<string>, id: string): Set<string> {
  const next = new Set(selected);
  if (next.has(id)) {
    next.delete(id);
  } else {
    next.add(id);
  }
  return next;
}

/**
 * 批量切换：若 ids 全部已选中则全部取消，否则全部选中。
 * ids 为空时返回原集合，避免无意义的状态更新。
 */
export function toggleMany(
  selected: Set<string>,
  ids: string[],
): Set<string> {
  if (ids.length === 0) return selected;
  const allSelected = ids.every((id) => selected.has(id));
  const next = new Set(selected);
  if (allSelected) {
    for (const id of ids) next.delete(id);
  } else {
    for (const id of ids) next.add(id);
  }
  return next;
}

/** 每组中可勾选（非保留）的文件 id。 */
export function selectableIds(group: DuplicateGroup): string[] {
  return group.files.filter((file) => !file.isKeep).map((file) => file.id);
}

export function allSelectableIds(groups: DuplicateGroup[]): string[] {
  return groups.flatMap(selectableIds);
}

/**
 * 应用用户在前端切换的“保留哪一份”覆盖表。
 * 覆盖 id 不存在于该组时回退到后端原始保留项（再回退到第一份）。
 */
export function applyKeepOverrides(
  groups: DuplicateGroup[],
  overrides: Record<string, string>,
): DuplicateGroup[] {
  return groups.map((group) => {
    const overrideId = overrides[group.id];
    const keepFile =
      (overrideId
        ? group.files.find((file) => file.id === overrideId)
        : undefined) ??
      group.files.find((file) => file.isKeep) ??
      group.files[0];
    return {
      ...group,
      files: group.files.map((file) => ({
        ...file,
        isKeep: keepFile ? file.id === keepFile.id : file.isKeep,
      })),
    };
  });
}

export interface DuplicateDeletionGroup {
  id: string;
  keepPath: string;
  deletePaths: string[];
}

/** 按当前展示的分组与保留项，生成后端删除请求需要的分组。 */
export function buildDuplicateDeletion(
  groups: DuplicateGroup[],
  selected: Set<string>,
): DuplicateDeletionGroup[] {
  return groups
    .map((group) => {
      const keep = group.files.find((file) => file.isKeep);
      if (!keep) return null;
      const deletePaths = group.files
        .filter((file) => !file.isKeep && selected.has(file.id))
        .map((file) => file.path);
      if (deletePaths.length === 0) return null;
      return { id: group.id, keepPath: keep.path, deletePaths };
    })
    .filter((group): group is DuplicateDeletionGroup => group !== null);
}

/** 去重并按字典序排列的分类列表。 */
export function categoryOptions(items: CacheItem[]): string[] {
  return Array.from(new Set(items.map((item) => item.category))).sort();
}

/** 按关键词（名称/路径/分类，忽略大小写）与分类过滤缓存条目。 */
export function filterCacheItems(
  items: CacheItem[],
  query: string,
  category: string,
): CacheItem[] {
  const keyword = query.trim().toLowerCase();
  return items.filter((item) => {
    if (category !== "all" && item.category !== category) return false;
    if (!keyword) return true;
    return (
      item.name.toLowerCase().includes(keyword) ||
      item.path.toLowerCase().includes(keyword) ||
      item.category.toLowerCase().includes(keyword)
    );
  });
}