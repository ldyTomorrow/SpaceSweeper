import { afterEach, describe, expect, it, vi } from "vitest";
import { isStringArray, readStored, writeStored } from "../persist";

afterEach(() => {
  vi.unstubAllGlobals();
});

function fakeStorage() {
  const data = new Map<string, string>();
  return {
    data,
    getItem: (key: string) => data.get(key) ?? null,
    setItem: (key: string, value: string) => {
      data.set(key, value);
    },
  };
}

describe("persist", () => {
  it("falls back when window/localStorage is unavailable", () => {
    expect(readStored("missing", ["app"], isStringArray)).toEqual(["app"]);
    expect(() => writeStored("key", ["app"])).not.toThrow();
  });

  it("reads stored arrays and validates shape", () => {
    const storage = fakeStorage();
    vi.stubGlobal("window", { localStorage: storage });

    writeStored("groups", ["app", "logs"]);
    expect(readStored("groups", ["app"], isStringArray)).toEqual([
      "app",
      "logs",
    ]);

    storage.data.set("groups", JSON.stringify(["app", 42]));
    expect(readStored("groups", ["app"], isStringArray)).toEqual(["app"]);
  });

  it("falls back on malformed JSON", () => {
    const storage = fakeStorage();
    storage.data.set("broken", "{not json");
    vi.stubGlobal("window", { localStorage: storage });
    expect(readStored("broken", 200)).toBe(200);
  });

  it("swallows write errors", () => {
    const storage = fakeStorage();
    storage.setItem = () => {
      throw new Error("quota exceeded");
    };
    vi.stubGlobal("window", { localStorage: storage });
    expect(() => writeStored("key", "value")).not.toThrow();
  });

  it("isStringArray rejects non-string members", () => {
    expect(isStringArray(["a", "b"])).toBe(true);
    expect(isStringArray(["a", 1])).toBe(false);
    expect(isStringArray("a")).toBe(false);
  });
});