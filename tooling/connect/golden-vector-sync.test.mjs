import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createPrivateKey, sign } from "node:crypto";
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, it } from "node:test";

import {
  canonicalHelloJson,
  canonicalManifestJson,
  checkHelloSsot,
} from "./golden-vector-sync.mjs";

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

/** PKCS8 prefix for a raw 32-byte Ed25519 seed. */
const ED25519_PKCS8_PREFIX = "302e020100300506032b657004220420";

/** Re-pin one member vector by re-signing its raw manifest (test only). */
function repinMember(ssot, block) {
  const key = createPrivateKey({
    key: Buffer.concat([
      Buffer.from(ED25519_PKCS8_PREFIX, "hex"),
      Buffer.from(ssot.seed_hex, "hex"),
    ]),
    format: "der",
    type: "pkcs8",
  });
  const bytes = Buffer.from(
    canonicalHelloJson(ssot.peer_id, ssot.nonce, block.manifest),
    "utf8",
  );
  block.jcs_hex = bytes.toString("hex");
  block.signature_b64u = sign(null, bytes, key).toString("base64url");
}

/** Assert check mode and --write both refuse, leaving every fixture intact. */
function assertRefusedWithoutWrites(dir, ssotPath, pattern) {
  const ssotBefore = readFileSync(ssotPath, "utf8");
  const copiesBefore = new Map(
    HELLO_COPIES.map((rel) => [rel, readFileSync(join(dir, rel), "utf8")]),
  );
  const check = runSync(dir);
  assert.notEqual(check.status, 0);
  assert.match(check.stderr, pattern);
  const write = runSync(dir, "--write");
  assert.notEqual(write.status, 0);
  // --write reports the same structural cause; no vector is refreshed.
  assert.match(write.stderr, pattern);
  assert.match(write.stderr, /--write aborted/);
  assert.equal(readFileSync(ssotPath, "utf8"), ssotBefore);
  for (const [rel, before] of copiesBefore) {
    assert.equal(readFileSync(join(dir, rel), "utf8"), before);
  }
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

  it("requires all three Pack arrays in the full golden case", () => {
    const missing = readJson(join(REPO_ROOT, SSOT_REL));
    delete missing.with_module_packs.manifest.module_packs.shared;
    const missingProblems = [];
    checkHelloSsot(missing, missingProblems, []);
    assert.ok(
      missingProblems.some((p) =>
        p.includes(
          "with_module_packs.manifest.module_packs.shared: expected an array of integers",
        ),
      ),
    );

    const empty = readJson(join(REPO_ROOT, SSOT_REL));
    empty.with_module_packs.manifest.module_packs = {};
    const emptyProblems = [];
    checkHelloSsot(empty, emptyProblems, []);
    assert.equal(
      emptyProblems.filter((p) =>
        p.includes("with_module_packs.manifest.module_packs.")
          && p.includes("expected an array of integers"),
      ).length,
      3,
    );
  });

  it("accepts an explicit empty Pack array but still rejects non-integer claims", () => {
    // The wire-legal `[]` opt-out is pinnable now that the generated type
    // keeps it, so the committed empty-array block must pass as-is.
    const clean = readJson(join(REPO_ROOT, SSOT_REL));
    const cleanProblems = [];
    const cleanRefreshable = [];
    checkHelloSsot(clean, cleanProblems, cleanRefreshable);
    assert.deepEqual(cleanProblems, []);
    assert.deepEqual(cleanRefreshable, []);

    for (const claim of [["1"], [1.5], "2", null]) {
      const mutated = readJson(join(REPO_ROOT, SSOT_REL));
      mutated.with_empty_module_packs.manifest.module_packs.dyadic = claim;
      const problems = [];
      checkHelloSsot(mutated, problems, []);
      assert.ok(
        problems.some((p) =>
          p.includes(
            "with_empty_module_packs.manifest.module_packs.dyadic: expected an array of integers in [0, 2^53-1]",
          ),
        ),
        `claim ${JSON.stringify(claim)} must be rejected`,
      );
    }
  });

  it("refuses a member without shared and writes nothing", () => {
    const dir = stageRepo();
    try {
      const ssotPath = join(dir, SSOT_REL);
      const ssot = readJson(ssotPath);
      delete ssot.with_module_packs.manifest.module_packs.shared;
      writeFileSync(ssotPath, JSON.stringify(ssot, null, 2) + "\n");
      assertRefusedWithoutWrites(
        dir,
        ssotPath,
        /with_module_packs\.manifest\.module_packs\.shared: expected an array of integers/,
      );
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe("derived manifest_json refresh (F3)", () => {
  it("accepts a real re-pin and --write refreshes only the derived JSON", () => {
    const dir = stageRepo();
    try {
      const ssotPath = join(dir, SSOT_REL);
      const ssot = readJson(ssotPath);
      const member = ssot.with_module_packs;
      member.manifest.module_packs.participant = [2];
      // Pins move with the raw manifest (a genuine re-pin); --write must keep
      // them byte-identical instead of regenerating cryptographic fields.
      repinMember(ssot, ssot.with_module_packs);
      const staleManifestJson = member.manifest_json;
      // manifest_json is deliberately left stale.
      writeFileSync(ssotPath, JSON.stringify(ssot, null, 2) + "\n");

      const check = runSync(dir);
      assert.notEqual(check.status, 0);
      assert.match(
        check.stderr,
        /with_module_packs\.manifest_json: not the canonical serde serialization/,
      );
      assert.doesNotMatch(check.stderr, /with_module_packs\.(jcs_hex|signature_b64u)/);

      const write = runSync(dir, "--write");
      assert.equal(write.status, 0, write.stderr);

      const refreshed = readJson(ssotPath);
      assert.equal(
        refreshed.with_module_packs.manifest_json,
        canonicalManifestJson(refreshed.with_module_packs.manifest),
      );
      assert.notEqual(
        refreshed.with_module_packs.manifest_json,
        staleManifestJson,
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

  it("refuses a well-formed JCS pin that does not match the raw manifest", () => {
    const dir = stageRepo();
    try {
      const ssotPath = join(dir, SSOT_REL);
      const ssot = readJson(ssotPath);
      const member = ssot.with_module_packs;
      member.manifest.module_packs.shared = [3];
      // Keep the derived JSON fresh so only the pin mismatch can fire.
      member.manifest_json = canonicalManifestJson(member.manifest);
      writeFileSync(ssotPath, JSON.stringify(ssot, null, 2) + "\n");
      assertRefusedWithoutWrites(
        dir,
        ssotPath,
        /with_module_packs\.jcs_hex: not the canonical JCS bytes/,
      );
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("refuses a well-formed signature that does not verify", () => {
    const dir = stageRepo();
    try {
      const ssotPath = join(dir, SSOT_REL);
      const ssot = readJson(ssotPath);
      const member = ssot.with_module_packs;
      member.manifest.module_packs.shared = [3];
      member.manifest_json = canonicalManifestJson(member.manifest);
      // Bytes match; the signature is over different data.
      member.jcs_hex = Buffer.from(
        canonicalHelloJson(ssot.peer_id, ssot.nonce, member.manifest),
        "utf8",
      ).toString("hex");
      member.signature_b64u = sign(
        null,
        Buffer.from("not the pinned bytes", "utf8"),
        createPrivateKey({
          key: Buffer.concat([
            Buffer.from(ED25519_PKCS8_PREFIX, "hex"),
            Buffer.from(ssot.seed_hex, "hex"),
          ]),
          format: "der",
          type: "pkcs8",
        }),
      ).toString("base64url");
      writeFileSync(ssotPath, JSON.stringify(ssot, null, 2) + "\n");
      assertRefusedWithoutWrites(
        dir,
        ssotPath,
        /with_module_packs\.signature_b64u: does not verify/,
      );
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe("top-level absent-member pins (DX-01)", () => {
  it("refuses a raw manifest edit without a top-level re-pin and writes nothing", () => {
    const dir = stageRepo();
    try {
      const ssotPath = join(dir, SSOT_REL);
      const ssot = readJson(ssotPath);
      ssot.manifest.namespaces = ["tampered-namespace"];
      // Keep both member blocks consistent with the edited raw manifest and
      // re-pin them, so ONLY the top-level absent-member pins are stale.
      for (const key of ["with_module_packs", "with_empty_module_packs"]) {
        const block = ssot[key];
        block.manifest = {
          ...ssot.manifest,
          module_packs: block.manifest.module_packs,
        };
        block.manifest_json = canonicalManifestJson(block.manifest);
        repinMember(ssot, block);
      }
      writeFileSync(ssotPath, JSON.stringify(ssot, null, 2) + "\n");

      assertRefusedWithoutWrites(
        dir,
        ssotPath,
        /hello\.jcs_hex: not the canonical JCS bytes of the raw manifest/,
      );
      // The stale pin stays structural; derived drift is not a refresh
      // candidate while the pins do not verify.
      const check = runSync(dir);
      assert.doesNotMatch(check.stderr, /hello: manifest_json/);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
