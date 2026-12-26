import { describe, it, expect } from 'vitest';
import {
  ALLOCATION_COLORS,
  ASSET_CLASSES,
  getAssetClassColor,
  normalizeAssetClass,
} from './asset-classification';

describe('asset-classification', () => {
  it('defines canonical asset classes and colors including Hybrid', () => {
    expect(ASSET_CLASSES).toContain('Equity');
    expect(ASSET_CLASSES).toContain('Debt');
    expect(ASSET_CLASSES).toContain('Hybrid');
    expect(ASSET_CLASSES).toContain('Arbitrage');
    expect(ASSET_CLASSES).toContain('Gold');
    expect(ASSET_CLASSES).toContain('Cash');
    expect(ASSET_CLASSES).toContain('Other');
    expect(ALLOCATION_COLORS.Equity).toBe('#3b82f6');
    expect(ALLOCATION_COLORS.Hybrid).toBe('#8b5cf6');
  });

  it('classifies arbitrage and bond funds accurately even when raw type is MUTUAL_FUND', () => {
    expect(normalizeAssetClass('Kotak Equity Arbitrage Fund - Direct Plan - Growth', 'MUTUAL_FUND')).toBe('Arbitrage');
    expect(normalizeAssetClass('ICICI Prudential All Seasons Bond Fund - Direct Plan', 'MUTUAL_FUND')).toBe('Debt');
    expect(normalizeAssetClass('HDFC Banking and PSU Debt Fund', 'MUTUAL_FUND')).toBe('Debt');
    expect(normalizeAssetClass('Sovereign Treasury Bond 2030', 'MUTUAL_FUND')).toBe('Debt');
    expect(normalizeAssetClass('Sovereign Gold Bond 2018-19 Series V')).toBe('Gold');
    expect(normalizeAssetClass('Nippon India Liquid Fund - Direct Plan - Growth')).toBe('Cash');
    expect(normalizeAssetClass('Parag Parikh Flexi Cap Fund', 'EQUITY')).toBe('Equity');
    expect(normalizeAssetClass('HDFC Balanced Advantage Fund')).toBe('Hybrid');
    expect(normalizeAssetClass('REIT', 'OTHER')).toBe('Other');
    expect(normalizeAssetClass('Bond', 'DEBT')).toBe('Debt');
    expect(normalizeAssetClass('Balanced', 'HYBRID')).toBe('Hybrid');
    expect(normalizeAssetClass('Arb', 'ARBITRAGE')).toBe('Arbitrage');
    expect(normalizeAssetClass('SGB', 'GOLD')).toBe('Gold');
    expect(normalizeAssetClass('Cash', 'CASH')).toBe('Cash');
    expect(normalizeAssetClass('Unknown', 'UNMAPPED')).toBe('Other');
  });

  it('returns canonical color for asset class labels', () => {
    expect(getAssetClassColor('Equity')).toBe('#3b82f6');
    expect(getAssetClassColor('Debt')).toBe('#10b981');
    expect(getAssetClassColor('Arbitrage')).toBe('#ec4899');
  });
});
