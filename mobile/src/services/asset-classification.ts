/**
 * @file asset-classification.ts
 * @description Canonical asset classification, token normalization, and color palette definitions.
 * Re-exported from @portfolio/core-view so Web and Mobile share a single source of truth.
 */

export {
  type CanonicalAssetClass,
  ASSET_CLASSES,
  ALLOCATION_COLORS,
  normalizeAssetClass,
} from '@portfolio/core-view';
