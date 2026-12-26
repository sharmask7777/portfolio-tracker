/**
 * @file date.ts
 * @description Deterministic, timezone-safe Indian locale date formatting utilities.
 */

const SHORT_MONTHS = [
  'Jan',
  'Feb',
  'Mar',
  'Apr',
  'May',
  'Jun',
  'Jul',
  'Aug',
  'Sep',
  'Oct',
  'Nov',
  'Dec',
] as const;

export interface DisplayDateOptions {
  /** Whether to render a 2-digit year (e.g. "26 Dec 26") or 4-digit year ("26 Dec 2026"). Default: '2-digit' */
  readonly yearFormat?: '2-digit' | 'numeric' | undefined;
  /** Fallback text when date is empty or invalid. Default: 'N/A' */
  readonly fallback?: string | undefined;
}

/**
 * Formats an ISO or Date value into a concise deterministic display string ("26 Dec 26" / "26 Dec 2026").
 * Uses UTC date components for bare `YYYY-MM-DD` strings and Date instances to avoid negative-TZ day shifts
 * and ICU inconsistencies across Hermes, JSC, and Node.
 *
 * @param input - Date instance, ISO string, or null/undefined
 * @param options - Formatting options
 * @returns Formatted date string or fallback
 */
export function formatDisplayDate(
  input: Date | string | null | undefined,
  options?: DisplayDateOptions
): string {
  const fallback = options?.fallback ?? 'N/A';
  if (!input) return fallback;

  const date = typeof input === 'string' ? new Date(input) : input;
  if (Number.isNaN(date.getTime())) return fallback;

  const day = date.getUTCDate();
  const month = SHORT_MONTHS[date.getUTCMonth()] ?? '';
  const fullYear = date.getUTCFullYear();
  const year = options?.yearFormat === 'numeric' ? String(fullYear) : String(fullYear % 100).padStart(2, '0');

  return `${day} ${month} ${year}`;
}
