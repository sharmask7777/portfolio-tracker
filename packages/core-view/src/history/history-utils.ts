/**
 * @file history-utils.ts
 * @description Shared historical portfolio range filtering and point downsampling helpers.
 */

export type HistoryRangePreset = '1M' | '3M' | '6M' | '1Y' | '3Y' | '5Y' | 'ALL';

export const HISTORY_RANGE_PRESETS: readonly HistoryRangePreset[] = [
  '1M',
  '3M',
  '6M',
  '1Y',
  '3Y',
  '5Y',
  'ALL',
] as const;

export interface DatedPoint {
  readonly date: string;
}

/**
 * Subtracts `months` from a UTC date while clamping the day to the last valid day of the target month.
 */
function subtractMonthsClamped(referenceDate: Date, months: number): Date {
  const year = referenceDate.getUTCFullYear();
  const month = referenceDate.getUTCMonth() - months;
  const day = referenceDate.getUTCDate();
  const lastDayOfTarget = new Date(Date.UTC(year, month + 1, 0)).getUTCDate();
  return new Date(Date.UTC(year, month, Math.min(day, lastDayOfTarget)));
}

/**
 * Filters a series of dated history points by the selected range preset relative to a reference date.
 *
 * @param historyData - Ordered list of dated points
 * @param selectedRange - Range preset ('1M' .. 'ALL')
 * @param referenceDate - Reference end date (defaults to now)
 * @returns Filtered subset of points
 */
export function filterHistoryByRange<T extends DatedPoint>(
  historyData: readonly T[],
  selectedRange: HistoryRangePreset,
  referenceDate: Date = new Date()
): T[] {
  if (historyData.length === 0) return [];
  if (selectedRange === 'ALL') return [...historyData];

  let startDate: Date;
  switch (selectedRange) {
    case '1M':
      startDate = subtractMonthsClamped(referenceDate, 1);
      break;
    case '3M':
      startDate = subtractMonthsClamped(referenceDate, 3);
      break;
    case '6M':
      startDate = subtractMonthsClamped(referenceDate, 6);
      break;
    case '1Y':
      startDate = subtractMonthsClamped(referenceDate, 12);
      break;
    case '3Y':
      startDate = subtractMonthsClamped(referenceDate, 36);
      break;
    case '5Y':
      startDate = subtractMonthsClamped(referenceDate, 60);
      break;
  }

  return historyData.filter((point) => new Date(point.date) >= startDate);
}

/**
 * Downsamples a history series to at most `maxPoints` while preserving the final snapshot.
 *
 * @param data - Input history points
 * @param maxPoints - Maximum number of points to retain (default: 300)
 * @returns Downsampled array
 */
export function sampleHistoryPoints<T>(data: readonly T[], maxPoints: number = 300): T[] {
  if (data.length <= maxPoints || maxPoints <= 0) return [...data];
  const interval = Math.ceil(data.length / maxPoints);
  return data.filter((_, index) => index % interval === 0 || index === data.length - 1);
}
