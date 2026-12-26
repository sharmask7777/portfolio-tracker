/**
 * @file scope-breakdowns.ts
 * @description Shared portfolio scope breakdown aggregation for Web FamilySelector and Mobile ScopeSelectorHeader.
 */

export interface ScopePanBreakdown {
  readonly pan: string;
  readonly currentValue: number;
  readonly folioCount: number;
}

export interface ScopeProfileRef {
  readonly pan?: string | null | undefined;
}

export interface ScopeBreakdownSummary<T extends ScopePanBreakdown = ScopePanBreakdown> {
  readonly totalValuation: number;
  readonly breakdownByPan: ReadonlyMap<string, T>;
  readonly totalFolioCount: number | undefined;
  readonly uniquePanCount: number;
}

/**
 * Computes normalized PAN breakdown lookup map, total valuation, total folio count,
 * and unique PAN count from server breakdowns and family profiles.
 *
 * @param panBreakdowns - Optional backend-computed PAN breakdowns
 * @param profiles - Stored family profiles
 * @param totalFolios - Optional explicit total active folio count
 * @returns Normalized scope breakdown summary
 */
export function computeScopeBreakdowns<T extends ScopePanBreakdown>(
  panBreakdowns: readonly T[] | undefined,
  profiles: readonly ScopeProfileRef[],
  totalFolios?: number | undefined
): ScopeBreakdownSummary<T> {
  const totalValuation =
    panBreakdowns && panBreakdowns.length > 0
      ? panBreakdowns.reduce((sum, item) => sum + (item.currentValue > 0 ? item.currentValue : 0), 0)
      : 0;

  const breakdownByPan = new Map<string, T>();
  if (panBreakdowns) {
    for (const item of panBreakdowns) {
      if (item.pan) {
        breakdownByPan.set(item.pan.trim().toUpperCase(), item);
      }
    }
  }

  let totalFolioCount: number | undefined;
  if (typeof totalFolios === 'number') {
    totalFolioCount = totalFolios;
  } else if (panBreakdowns && panBreakdowns.length > 0) {
    totalFolioCount = panBreakdowns.reduce((sum, item) => sum + item.folioCount, 0);
  }

  const uniquePanCount =
    panBreakdowns && panBreakdowns.length > 0
      ? panBreakdowns.length
      : new Set(
          profiles
            .map((p) => (p.pan ? p.pan.trim().toUpperCase() : ''))
            .filter(Boolean)
        ).size;

  return {
    totalValuation,
    breakdownByPan,
    totalFolioCount,
    uniquePanCount,
  };
}

/**
 * Computes the rounded percentage share of total corpus for a given PAN breakdown.
 *
 * @param breakdown - Optional PAN breakdown entry
 * @param totalValuation - Total portfolio corpus valuation
 * @returns Rounded integer percentage or null if unavailable
 */
export function computeCorpusSharePct(
  breakdown: ScopePanBreakdown | undefined,
  totalValuation: number
): number | null {
  if (totalValuation <= 0 || !breakdown || breakdown.currentValue <= 0) {
    return null;
  }
  return Math.round((breakdown.currentValue / totalValuation) * 100);
}
