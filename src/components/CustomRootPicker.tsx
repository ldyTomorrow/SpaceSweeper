import { invoke } from "@tauri-apps/api/core";
import { toErrorMessage } from "../lib/format";
import { FolderIcon } from "./Icons";

interface CustomRootPickerProps {
  customRoots: string[];
  selectedRoots: Set<string>;
  disabled: boolean;
  onChange: (customRoots: string[], selectedRoots: Set<string>) => void;
  onDirty?: () => void;
  onError: (message: string) => void;
}

function baseName(path: string): string {
  const parts = path.split("/").filter(Boolean);
  return parts.length > 0 ? parts[parts.length - 1] : path;
}

/// 自定义扫描目录选择器（大文件 / 重复文件共用）。
/// 选择目录后立即在「本次会话」内授权删除；重启应用后授权自动失效。
export function CustomRootPicker({
  customRoots,
  selectedRoots,
  disabled,
  onChange,
  onDirty,
  onError,
}: CustomRootPickerProps) {
  const addRoot = async () => {
    if (disabled) return;
    try {
      const picked = await invoke<string | null>("choose_directory");
      if (!picked) return;
      const resolved = await invoke<string>("authorize_scan_root", {
        path: picked,
      });
      if (customRoots.includes(resolved)) {
        const nextSelected = new Set(selectedRoots);
        nextSelected.add(resolved);
        onChange(customRoots, nextSelected);
      } else {
        const nextSelected = new Set(selectedRoots);
        nextSelected.add(resolved);
        onChange([...customRoots, resolved], nextSelected);
      }
      onDirty?.();
    } catch (error) {
      onError(toErrorMessage(error));
    }
  };

  const toggleRoot = (path: string) => {
    if (disabled) return;
    const nextSelected = new Set(selectedRoots);
    if (nextSelected.has(path)) {
      nextSelected.delete(path);
    } else {
      nextSelected.add(path);
    }
    onChange(customRoots, nextSelected);
    onDirty?.();
  };

  const removeRoot = (path: string) => {
    if (disabled) return;
    const nextSelected = new Set(selectedRoots);
    nextSelected.delete(path);
    onChange(
      customRoots.filter((root) => root !== path),
      nextSelected,
    );
    onDirty?.();
  };

  return (
    <>
      {customRoots.map((path) => {
        const active = selectedRoots.has(path);
        return (
          <span className="custom-root-chip" key={path}>
            <button
              type="button"
              className={`option-chip${active ? " is-active" : ""}`}
              onClick={() => toggleRoot(path)}
              disabled={disabled}
              aria-pressed={active}
              title={path}
            >
              <span>{baseName(path)}</span>
              <small>自定义目录</small>
            </button>
            <button
              type="button"
              className="custom-root-remove"
              onClick={() => removeRoot(path)}
              disabled={disabled}
              aria-label={`移除自定义目录 ${path}`}
              title="从扫描列表移除（不会删除目录）"
            >
              ×
            </button>
          </span>
        );
      })}
      <button
        type="button"
        className="option-chip option-chip-add"
        onClick={() => void addRoot()}
        disabled={disabled}
      >
        <FolderIcon size={14} />
        <span>添加目录…</span>
      </button>
    </>
  );
}