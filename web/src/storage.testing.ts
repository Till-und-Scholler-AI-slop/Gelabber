import { vi } from "vitest";

/** Stubs an empty `localStorage` whose keys can be listed, and returns what
 * it holds. */
export function stubLocalStorage(): Record<string, string> {
  const stored: Record<string, string> = {};
  vi.stubGlobal(
    "localStorage",
    new Proxy(
      {
        getItem: (key: string) => stored[key] ?? null,
        setItem: (key: string, value: string) => {
          stored[key] = value;
        },
        removeItem: (key: string) => {
          delete stored[key];
        },
      },
      {
        ownKeys: () => Object.keys(stored),
        getOwnPropertyDescriptor: () => ({
          enumerable: true,
          configurable: true,
        }),
      },
    ),
  );
  return stored;
}
