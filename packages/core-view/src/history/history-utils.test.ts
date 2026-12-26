import { describe, it, expect } from 'vitest';
import {
  HISTORY_RANGE_PRESETS,
  filterHistoryByRange,
  sampleHistoryPoints,
} from './history-utils';

describe('history-utils', () => {
  const sample = [
    { date: '2025-01-01', value: 100 },
    { date: '2026-09-01', value: 120 },
    { date: '2026-11-01', value: 130 },
    { date: '2026-12-26', value: 140 },
  ];

  it('exposes canonical 7 range presets', () => {
    expect(HISTORY_RANGE_PRESETS).toEqual(['1M', '3M', '6M', '1Y', '3Y', '5Y', 'ALL']);
  });

  it('filters by range relative to reference date', () => {
    const ref = new Date('2026-12-26');
    expect(filterHistoryByRange([], '1M', ref)).toEqual([]);
    expect(filterHistoryByRange(sample, 'ALL', ref)).toHaveLength(4);
    expect(filterHistoryByRange(sample, '1M', ref)).toHaveLength(1);
    expect(filterHistoryByRange(sample, '3M', ref)).toHaveLength(2);
    expect(filterHistoryByRange(sample, '6M', ref)).toHaveLength(3);
    expect(filterHistoryByRange(sample, '1Y', ref)).toHaveLength(3);
    expect(filterHistoryByRange(sample, '3Y', ref)).toHaveLength(4);
    expect(filterHistoryByRange(sample, '5Y', ref)).toHaveLength(4);
  });

  it('clamps month-end dates without overflowing into the next month', () => {
    const ref = new Date('2026-03-31T00:00:00Z');
    const points = [
      { date: '2026-02-28', value: 1 },
      { date: '2026-03-01', value: 2 },
      { date: '2026-03-31', value: 3 },
    ];
    expect(filterHistoryByRange(points, '1M', ref)).toHaveLength(3);
  });

  it('downsamples long series while preserving final point', () => {
    const longSeries = Array.from({ length: 1000 }, (_, i) => ({ date: `2026-01-${i}`, value: i }));
    const sampled = sampleHistoryPoints(longSeries, 100);
    expect(sampled.length).toBeLessThanOrEqual(101);
    expect(sampled[sampled.length - 1]).toEqual(longSeries[longSeries.length - 1]);
  });
});
