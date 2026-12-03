import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, it } from "node:test";

import { canonicalManifestJson, checkHelloSsot } from "./golden-vector-sync.mjs";

const REPO_ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..");

const FIXTURE_DIRS = [
  "crates/spoke-connect/tests/fixtures",
  "packages/spoke-connect-ts/tests/fixtures",
  "crates/spoke-connect/bindings/csharp/Smoke/fixtures",
  "crates/spoke-connect/bindings/kotlin/Smoke/fixtures",
  "crates/spoke-connect/bindings/swift/Smoke/fixtures",
  "crates/spoke-connect/bindings/swift/IosSmoke/Tests/IosSmokeTests/fixtures",
];

const SSOT_REL = "crates/spoke-connect/tests/fixtures/golden-hello.json";
const HELLO_COPIES = [
  "packages/spoke-connect-ts/tests/fixtures/golden-hello.json",
  "crates/spoke-connect/bindings/csharp/Smoke/fixtures/golden-hello.json",
  "crates/spoke-connect/bindings/kotlin/Smoke/fixtures/golden-hello.json",
  "crates/spoke-connect/bindings/swift/Smoke/fixtures/golden-hello.json",
  "crates/spoke-connect/bindings/swift/IosSmoke/Tests/IosSmokeTests/fixtures/golden-hello.json",
];

/**
 * Stage the sync gate plus its fixtures in a temp repo. The gate resolves
 * REPO_ROOT from its own path, so a copy under `tooling/connect/` makes the
 * real CLI runnable against mutated fixtures without touching the checkout.
 */
function stageRepo() {
  const dir = mkdtempSync(join(tmpdir(), "golden-vector-sync-"));
  cpSync(
    fileURLToPath(new URL("./golden-vector-sync.mjs", import.meta.url)),
    join(dir, "tooling/connect/golden-vector-sync.mjs"),
  );
  for (const rel of FIXTURE_DIRS) {
    cpSync(join(REPO_ROOT, rel), join(dir, rel), { recursive: true });
  }
  return dir;
}

function runSync(dir, ...args) {
  return spawnSync(
    process.execPath,
    [join(dir, "tooling/connect/golden-vector-sync.mjs"), ...args],
    { cwd: dir, encoding: "utf8" },
  );
}

function readJson(path) {
  return JSON.parse(readFileSync(path, "utf8"));
}

describe("with_module_packs structural gate (F2)", () => {
  it("rejects an unknown Pack key and never propagates it on --write", () => {
    const dir = stageRepo();
    try {
      const ssotPath = join(dir, SSOT_REL);
      const copiesBefore = new Map(
        HELLO_COPIES.map((rel) => [rel, readFileSync(join(dir, rel), "utf8")]),
      );
      const ssot = readJson(ssotPath);
      ssot.with_module_packs.manifest.module_packs.future_pack = [7];
      // The old silent-drop canonical form left the stale-derived check
      // green, so only a shape gate can catch the extra key.
      ssot.with_module_packs.manifest_json = canonicalManifestJson(
        ssot.with_module_packs.manifest,
      );
      const mutatedText = JSON.stringify(ssot, null, 2) + "\n";
      writeFileSync(ssotPath, mutatedText);

      const check = runSync(dir);
      assert.notEqual(check.status, 0);
      assert.match(check.stderr, /unknown Pack key/);

      const write = runSync(dir, "--write");
      assert.notEqual(write.status, 0);
      assert.match(write.stderr, /--write aborted/);
      // Rejection happens before any SSOT/copy write.
      assert.equal(readFileSync(ssotPath, "utf8"), mutatedText);
      for (const [rel, before] of copiesBefore) {
        assert.equal(readFileSync(join(dir, rel), "utf8"), before);
      }
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("reports module_packs: null as a structural problem instead of throwing", () => {
    const ssot = readJson(join(REPO_ROOT, SSOT_REL));
    ssot.with_module_packs.manifest.module_packs = null;
    const problems = [];
    const refreshable = [];

    assert.doesNotThrow(() => checkHelloSsot(ssot, problems, refreshable));
    assert.ok(
      problems.some((p) =>
        p.includes("module_packs: expected an object"),
      ),
    );
    assert.deepEqual(refreshable, []);
  });
});

describe("derived manifest_json refresh (F3)", () => {
  it("fails check mode on stale derived JSON and --write refreshes only it", () => {
    const dir = stageRepo();
    try {
      const ssotPath = join(dir, SSOT_REL);
      const ssot = readJson(ssotPath);
      const member = ssot.with_module_packs;
      member.manifest.module_packs.participant = [2];
      // Pins move with the raw manifest (a real re-pin); --write must keep
      // them byte-identical instead of regenerating cryptographic fields.
      member.jcs_hex = "ab".repeat(325);
      member.signature_b64u = "A".repeat(86);
      // manifest_json is deliberately left stale.
      writeFileSync(ssotPath, JSON.stringify(ssot, null, 2) + "\n");

      const check = runSync(dir);
      assert.notEqual(check.status, 0);
      assert.match(
        check.stderr,
        /with_module_packs\.manifest_json: not the canonical serde serialization/,
      );

      const write = runSync(dir, "--write");
      assert.equal(write.status, 0, write.stderr);

      const refreshed = readJson(ssotPath);
      assert.equal(
        refreshed.with_module_packs.manifest_json,
        canonicalManifestJson(refreshed.with_module_packs.manifest),
      );
      assert.notEqual(
        refreshed.with_module_packs.manifest_json,
        member.manifest_json,
      );
      assert.deepEqual(
        refreshed.with_module_packs.manifest.module_packs.participant,
        [2],
      );
      assert.equal(refreshed.with_module_packs.jcs_hex, member.jcs_hex);
      assert.equal(
        refreshed.with_module_packs.signature_b64u,
        member.signature_b64u,
      );
      // The already-fresh top-level derived field and both pin sets stay put.
      assert.equal(refreshed.manifest_json, ssot.manifest_json);
      assert.equal(refreshed.jcs_hex, ssot.jcs_hex);
      assert.equal(refreshed.signature_b64u, ssot.signature_b64u);

      const ssotText = readFileSync(ssotPath, "utf8");
      for (const rel of HELLO_COPIES) {
        assert.equal(readFileSync(join(dir, rel), "utf8"), ssotText);
      }
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
