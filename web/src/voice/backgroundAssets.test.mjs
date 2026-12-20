// The camera backgrounds' module (GEL-184) is built by hand from the desktop
// app's crate. What is committed has to be what the client asks for, and has
// to come from the source as it is now.
import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

import { SEGMENTATION_HASH } from "./background.ts";
import { BACKDROPS } from "./backgroundMessages.ts";

const web = join(import.meta.dirname, "../..");
const crate = join(web, "../desktop/background");
const read = (...path) => readFileSync(join(...path));
const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");
const provenance = JSON.parse(
  read(web, "public/video/SEGMENTATION-PROVENANCE.json").toString(),
);

describe("the segmentation module", () => {
  it("is the file the client, the build script and the provenance name", () => {
    const hash = sha256(read(web, "public/video/segmentation.wasm"));
    expect(SEGMENTATION_HASH).toBe(hash);
    expect(provenance.wasmSha256).toBe(hash);
    expect(
      read(web, "scripts/video/build-segmentation.sh").toString(),
    ).toContain(`WASM_SHA256=${hash}\n`);
  });

  it("contains the pinned model, unchanged", () => {
    const model = read(crate, "model/selfie_segmentation.tflite");
    const source = JSON.parse(read(crate, "model/PROVENANCE.json").toString());
    expect(source.modelSha256).toBe(sha256(model));
    expect(provenance.modelSha256).toBe(sha256(model));
    expect(read(web, "public/video/segmentation.wasm").includes(model)).toBe(
      true,
    );
  });

  it("was built from the source as it is: after a change there, run web/scripts/video/build-segmentation.sh --update", () => {
    const digest = createHash("sha256");
    const wrapper = join(web, "scripts/video/segmentation");
    for (const file of [
      ...readdirSync(join(crate, "src"))
        .sort()
        .map((name) => join(crate, "src", name)),
      join(wrapper, "Cargo.toml"),
      join(wrapper, "Cargo.lock"),
      join(wrapper, "src/lib.rs"),
    ])
      digest.update(readFileSync(file));
    expect(provenance.sourceSha256).toBe(digest.digest("hex"));
  });

  it("knows the backgrounds the client offers, in the same order", () => {
    const source = read(crate, "src/backdrop.rs").toString();
    const ids = [...source.matchAll(/Self::\w+ => "(\w+)"/g)].map(
      ([, id]) => id,
    );
    expect(ids).toEqual([...BACKDROPS]);
  });
});
