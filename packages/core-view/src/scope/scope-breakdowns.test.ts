import { describe, it, expect } from 'vitest';
import { computeCorpusSharePct, computeScopeBreakdowns } from './scope-breakdowns';

describe('scope-breakdowns', () => {
  const breakdowns = [
    { pan: 'alpac1001a', currentValue: 970, folioCount: 8 },
    { pan: 'BLPAC2002B', currentValue: 30, folioCount: 1 },
  ];

  it('computes normalized map, valuation, folio count, and unique PANs', () => {
    const summary = computeScopeBreakdowns(breakdowns, [{ pan: 'ALPAC1001A' }]);
    expect(summary.totalValuation).toBe(1000);
    expect(summary.totalFolioCount).toBe(9);
    expect(summary.uniquePanCount).toBe(2);
    expect(summary.breakdownByPan.get('ALPAC1001A')?.folioCount).toBe(8);
  });

  it('falls back to profile PANs when panBreakdowns are absent', () => {
    const summary = computeScopeBreakdowns(undefined, [{ pan: 'ALPAC1001A' }, { pan: '' }, { pan: 'BLPAC2002B' }]);
    expect(summary.totalValuation).toBe(0);
    expect(summary.totalFolioCount).toBeUndefined();
    expect(summary.uniquePanCount).toBe(2);
  });

  it('computes rounded corpus share percentage', () => {
    expect(computeCorpusSharePct(breakdowns[0], 1000)).toBe(97);
    expect(computeCorpusSharePct(breakdowns[1], 1000)).toBe(3);
    expect(computeCorpusSharePct(undefined, 1000)).toBeNull();
    expect(computeCorpusSharePct(breakdowns[0], 0)).toBeNull();
  });
});
