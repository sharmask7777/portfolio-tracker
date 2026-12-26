/**
 * @file date.ts
 * @description Shared Indian locale date formatting utilities.
 */

export interface DisplayDateOptions {
  /** Whether to render a 2-digit year (e.g. "26 Dec 26") or 4-digit year ("26 Dec 2026"). Default: '2-digit' */
  readonly yearFormat?: '2-digit' | 'numeric' | undefined;
  /** Fallback text when date is empty or invalid. Default: 'N/A' */
  readonly fallback?: string | undefined;
}

/**
 * Formats an ISO or Date value into a concise Indian locale display string.
 *
 * @param input - Date instance, ISO string, or null/undefined
 * @param options - Formatting options
 * @returns Formatted date string (e.g. "26 Dec 26") or fallback
 */
export function formatDisplayDate(
  input: Date | string | null | undefined,
  options?: DisplayDateOptions
): string {
  const fallback = options?.fallback ?? 'N/A';
  if (!input) return fallback;

  const date = typeof input === 'string' ? new Date(input) : input;
  if (Number.isNaN(date.getTime())) return fallback;

  return date
    .toLocaleDateString('en-IN', {
      day: 'numeric',
      month: 'short',
      year: options?.yearFormat ?? '2-digit',
    })
    .replace(/\u2019/g, '')
    .trim();
}
