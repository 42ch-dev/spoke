import { describe, expect, it } from "vitest";

import { isValidSourceAnchor } from "./validate.js";

const DIGEST = { algorithm: "sha256", value: "a".repeat(64) };
const SNAPSHOT = { system: "git", revision: "4f3c1a0" };

function anchor(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return { schema_version: 1, source_id: "src_1", extensions: {}, ...overrides };
}

describe("isValidSourceAnchor", () => {
  it.each([
    ["without digest or snapshot", anchor()],
    ["with a digest only", anchor({ span_digest: DIGEST })],
    ["with a snapshot only", anchor({ source_snapshot: SNAPSHOT })],
    [
      "with a system-less snapshot",
      anchor({ source_snapshot: { revision: "v1.2.3" } }),
    ],
    [
      "with a digest and a snapshot",
      anchor({ span_digest: DIGEST, source_snapshot: SNAPSHOT }),
    ],
    [
      "with a span, label, and MIME type",
      anchor({
        span: { start: 0, end: 12 },
        label: "Act I",
        mime_type: "text/plain",
        span_digest: DIGEST,
        source_snapshot: SNAPSHOT,
      }),
    ],
  ])("accepts an anchor %s", (_label, value) => {
    expect(isValidSourceAnchor(value)).toBe(true);
  });

  it.each([
    ["uppercase digest hex", anchor({ span_digest: { algorithm: "sha256", value: "A".repeat(64) } })],
    ["63-hex digest", anchor({ span_digest: { algorithm: "sha256", value: "a".repeat(63) } })],
    ["65-hex digest", anchor({ span_digest: { algorithm: "sha256", value: "a".repeat(65) } })],
    ["missing algorithm", anchor({ span_digest: { value: "a".repeat(64) } })],
    ["unknown algorithm", anchor({ span_digest: { algorithm: "md5", value: "a".repeat(64) } })],
    ["missing digest value", anchor({ span_digest: { algorithm: "sha256" } })],
    ["unknown digest key", anchor({ span_digest: { ...DIGEST, salt: "x" } })],
    ["missing snapshot revision", anchor({ source_snapshot: { system: "git" } })],
    ["empty snapshot revision", anchor({ source_snapshot: { revision: "" } })],
    ["empty snapshot system", anchor({ source_snapshot: { system: "", revision: "abc" } })],
    ["unknown snapshot key", anchor({ source_snapshot: { ...SNAPSHOT, ref: "main" } })],
    ["null span", anchor({ span: null })],
    ["null label", anchor({ label: null })],
    ["null mime_type", anchor({ mime_type: null })],
    ["null span_digest", anchor({ span_digest: null })],
    ["null source_snapshot", anchor({ source_snapshot: null })],
    ["null digest algorithm", anchor({ span_digest: { algorithm: null, value: "a".repeat(64) } })],
    ["null digest value", anchor({ span_digest: { algorithm: "sha256", value: null } })],
    ["null snapshot revision", anchor({ source_snapshot: { revision: null } })],
    ["null snapshot system", anchor({ source_snapshot: { system: null, revision: "abc" } })],
    ["unknown top-level key", anchor({ content_digest: "x" })],
    ["invalid span keys", anchor({ span: { start: 0, end: 1, unit: "char" } })],
    ["non-finite span", anchor({ span: { start: 0, end: Number.POSITIVE_INFINITY } })],
    ["schema_version 0", anchor({ schema_version: 0 })],
    ["schema_version above 2^53-1", anchor({ schema_version: 2 ** 53 })],
    ["non-string source_id", anchor({ source_id: 7 })],
    ["missing extensions", { schema_version: 1, source_id: "src_1" }],
    ["null extensions", anchor({ extensions: null })],
    ["invalid extension namespace", anchor({ extensions: { Product: {} } })],
    ["non-object extension bag", anchor({ extensions: { product: "x" } })],
    ["non-object anchor", null],
    ["array anchor", []],
  ])("rejects %s", (_label, value) => {
    expect(isValidSourceAnchor(value)).toBe(false);
  });

  it("rejects a digest whose required members are inherited getters", () => {
    const inheritedDigest = Object.create({
      get algorithm() {
        return "sha256";
      },
      get value() {
        return "a".repeat(64);
      },
    });
    expect(isValidSourceAnchor(anchor({ span_digest: inheritedDigest }))).toBe(false);
  });

  it("rejects an optional member explicitly set to undefined", () => {
    expect(isValidSourceAnchor(anchor({ label: undefined }))).toBe(false);
  });
});
