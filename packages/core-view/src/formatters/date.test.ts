import { describe, it, expect } from 'vitest';
import { formatDisplayDate } from './date';

describe('formatDisplayDate', () => {
  it('formats valid ISO date strings in Indian locale', () => {
    expect(formatDisplayDate('2026-12-26')).toBe('26 Dec 26');
    expect(formatDisplayDate('2026-12-26', { yearFormat: 'numeric' })).toBe('26 Dec 2026');
  });

  it('returns fallback for null, undefined, or invalid input', () => {
    expect(formatDisplayDate(null)).toBe('N/A');
    expect(formatDisplayDate(undefined, { fallback: '—' })).toBe('—');
    expect(formatDisplayDate('not-a-date')).toBe('N/A');
  });
});
