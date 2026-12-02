const RFC3339_TIMESTAMP_RE =
  /^(\d{4})-(\d{2})-(\d{2})[Tt](\d{2}):(\d{2}):(\d{2})(?:\.(\d+))?(?:[Zz]|([+-])(\d{2}):(\d{2}))$/;

/** UTC minute, second (0–60) and nanosecond fields of one strict timestamp. */
export type StrictInstant = readonly [
  utcMinutes: number,
  second: number,
  nanos: number,
];

/**
 * Parse one strict RFC 3339 `date-time` into the D12 comparison tuple.
 * `utcMinutes` excludes seconds and fractions so an accepted `:60` still
 * orders inside its own minute; offsets are whole minutes.
 */
export function parseStrictInstant(value: string): StrictInstant | undefined {
  // Grammar matches the raw wire string exactly as received — no trim;
  // whitespace-wrapped values refuse.
  const rfc3339 = RFC3339_TIMESTAMP_RE.exec(value);
  if (rfc3339 === null) {
    return undefined;
  }
  if (
    !isCalendarDateTimeValid(
      rfc3339[1],
      rfc3339[2],
      rfc3339[3],
      rfc3339[4],
      rfc3339[5],
      rfc3339[6],
    )
  ) {
    return undefined;
  }
  const sign = rfc3339[8];
  if (
    sign !== undefined &&
    (Number(rfc3339[9]) > 23 || Number(rfc3339[10]) > 59)
  ) {
    return undefined;
  }
  const offsetMinutes =
    sign === undefined
      ? 0
      : (sign === "+" ? 1 : -1) * (Number(rfc3339[9]) * 60 + Number(rfc3339[10]));
  const utcMinutes =
    dayNumber(Number(rfc3339[1]), Number(rfc3339[2]), Number(rfc3339[3])) *
      1440 +
    Number(rfc3339[4]) * 60 +
    Number(rfc3339[5]) -
    offsetMinutes;
  // Right-pad then truncate, so `.5` and `.500000000` are the same instant.
  const nanos =
    rfc3339[7] === undefined
      ? 0
      : Number(`${rfc3339[7]}000000000`.slice(0, 9));
  return [utcMinutes, Number(rfc3339[6]), nanos];
}

/**
 * Strict RFC 3339 `date-time` gate with its mandatory offset (`Z` or `±hh:mm`).
 * Calendar and clock validity match the Rust parser (`DateTime::parse_from_rfc3339`
 * behind the shared ASCII grammar gate), including leap second `:60` and the
 * `±23:59` offset ceiling. The accept/reject contract is pinned by the shared
 * fixture `fixtures/timestamp-parity-cases.json`, asserted by both suites.
 * Exported for the cognition validators, which reuse the same Timestamp gate.
 */
export function isStrictTimestamp(value: string): boolean {
  return parseStrictInstant(value) !== undefined;
}

/** Lexicographic D12 compare: `(utcMinutes, second, nanos)`. */
export function compareStrictInstants(
  a: StrictInstant,
  b: StrictInstant,
): -1 | 0 | 1 {
  if (a[0] !== b[0]) {
    return a[0] < b[0] ? -1 : 1;
  }
  if (a[1] !== b[1]) {
    return a[1] < b[1] ? -1 : 1;
  }
  if (a[2] !== b[2]) {
    return a[2] < b[2] ? -1 : 1;
  }
  return 0;
}

// `Date` supplies only the proleptic-Gregorian day number; `Date.parse` would
// drop sub-millisecond fractions and reorder `:60`.
function dayNumber(year: number, month: number, day: number): number {
  const date = new Date(0);
  date.setUTCFullYear(year, month - 1, day);
  return Math.floor(date.getTime() / 86_400_000);
}

function isCalendarDateTimeValid(
  year: string,
  month: string,
  day: string,
  hour: string,
  minute: string,
  second: string,
): boolean {
  const y = Number(year);
  const mo = Number(month);
  const d = Number(day);
  const h = Number(hour);
  const mi = Number(minute);
  const s = Number(second);
  if (mo < 1 || mo > 12 || d < 1 || d > 31) {
    return false;
  }
  if (h > 23 || mi > 59 || s > 60) {
    return false;
  }

  const dt = new Date(0);
  dt.setUTCHours(h, mi, s === 60 ? 59 : s, 0);
  dt.setUTCFullYear(y, mo - 1, d);
  return (
    dt.getUTCFullYear() === y &&
    dt.getUTCMonth() === mo - 1 &&
    dt.getUTCDate() === d &&
    dt.getUTCHours() === h &&
    dt.getUTCMinutes() === mi &&
    (s === 60 || dt.getUTCSeconds() === s)
  );
}
