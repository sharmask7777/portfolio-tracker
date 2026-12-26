/**
 * @file financial-year.ts
 * @description Shared Indian Financial Year (April 1 - March 31) calculation helpers.
 */

/**
 * Returns the Indian Financial Year string (e.g. "2026-27") for a given date.
 * Months April (3) through December (11) map to year-(year+1).
 * Months January (0) through March (2) map to (year-1)-year.
 *
 * @param date - Reference date (defaults to current date)
 * @returns Indian Financial Year label in YYYY-YY format
 */
export function getCurrentFinancialYear(date: Date = new Date()): string {
  const year = date.getFullYear();
  const month = date.getMonth();
  const startYear = month >= 3 ? year : year - 1;
  const endShort = String((startYear + 1) % 100).padStart(2, '0');
  return `${startYear}-${endShort}`;
}

/**
 * Returns a descending list of recent Indian Financial Years starting from the active FY.
 *
 * @param count - Number of financial years to return (default: 4)
 * @param date - Reference date (defaults to current date)
 * @returns Array of FY labels (e.g. ["2026-27", "2025-26", "2024-25", "2023-24"])
 */
export function getRecentFinancialYears(count: number = 4, date: Date = new Date()): string[] {
  const year = date.getFullYear();
  const month = date.getMonth();
  const startYear = month >= 3 ? year : year - 1;
  const result: string[] = [];

  for (let i = 0; i < count; i += 1) {
    const sy = startYear - i;
    const endShort = String((sy + 1) % 100).padStart(2, '0');
    result.push(`${sy}-${endShort}`);
  }

  return result;
}
