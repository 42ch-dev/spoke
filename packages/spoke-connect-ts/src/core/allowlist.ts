// see docs/reference/connect.md §Auth methods

/** Whether `peerId` is on the allowlist. An empty allowlist rejects every peer (fail-closed). */
export function isAllowlisted(allowlist: readonly string[], peerId: string): boolean {
  // simplify: linear scan; upgrade: switch to a Set if allowlists grow past a
  // handful of peers.
  return allowlist.includes(peerId);
}
