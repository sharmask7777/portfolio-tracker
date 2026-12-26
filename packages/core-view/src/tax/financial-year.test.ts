import { describe, it, expect } from 'vitest';
import { getCurrentFinancialYear, getRecentFinancialYears } from './financial-year';

describe('financial-year', () => {
  it('maps April-December to startYear-(startYear+1) in IST', () => {
    expect(getCurrentFinancialYear(new Date('2026-12-26'))).toBe('2026-27');
    expect(getCurrentFinancialYear(new Date('2026-04-01'))).toBe('2026-27');
    // 2026-03-31T20:00:00Z is 2026-04-01T01:30:00+05:30 (IST) -> FY 2026-27
    expect(getCurrentFinancialYear(new Date('2026-03-31T20:00:00Z'))).toBe('2026-27');
  });

  it('maps January-March to (year-1)-year', () => {
    expect(getCurrentFinancialYear(new Date('2026-03-31'))).toBe('2025-26');
    expect(getCurrentFinancialYear(new Date('2026-01-15'))).toBe('2025-26');
  });

  it('returns descending list of recent financial years', () => {
    expect(getRecentFinancialYears(4, new Date('2026-12-26'))).toEqual([
      '2026-27',
      '2025-26',
      '2024-25',
      '2023-24',
    ]);
  });
});
