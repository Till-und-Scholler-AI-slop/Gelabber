/* global URL */
// For checks: loads a module of this folder with its imports replaced.
import { readFile } from "node:fs/promises";
import vm from "node:vm";

/** The exports of `file`, run in a context that has only `globals`. An import
 * that `mocks` does not name is the real one. */
export async function loadMocked(file, mocks, globals = {}) {
  const url = new URL(file, import.meta.url);
  const context = vm.createContext(globals);
  const source = new vm.SourceTextModule(await readFile(url, "utf8"), {
    context,
    identifier: url.href,
    initializeImportMeta: (meta) => {
      meta.url = url.href;
    },
  });
  await source.link(async (name) => {
    const exports = mocks[name] ?? (await import(name));
    return new vm.SyntheticModule(
      Object.keys(exports),
      function () {
        for (const [key, value] of Object.entries(exports))
          this.setExport(key, value);
      },
      { context },
    );
  });
  await source.evaluate();
  return source.namespace;
}
