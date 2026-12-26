/**
 * @file NetWorthCard.tsx
 * @description Overview card showing total portfolio net worth, invested principal, and returns with XIRR/ABS mode toggle.
 */

import React from 'react';
import { StyleSheet, Text, View } from 'react-native';
import {
  formatIndianRupee,
  UI_LABELS,
  type PerformanceMode,
} from '@portfolio/core-view';
import { formatPct } from '../services/portfolio-service';
import { PerformanceModeToggle } from './Common/PerformanceModeToggle';

/**
 * Props for {@link NetWorthCard}.
 */
export interface NetWorthCardProps {
  /** Total portfolio current market valuation amount in INR */
  totalCurrentValue: number;
  /** Total invested principal cost amount in INR */
  totalInvestedCost: number;
  /** Unrealized profit or loss in INR */
  unrealizedGain: number;
  /** Unrealized return percentage */
  unrealizedGainPct: number;
  /** Optional performance mode toggle state: 'XIRR' or 'ABS' */
  performanceMode?: PerformanceMode | undefined;
  /** Optional overall annualized XIRR rate (decimal or percentage) */
  overallXirr?: number | undefined;
  /** Optional callback invoked when performance mode toggle is switched */
  onTogglePerformanceMode?: ((mode: PerformanceMode) => void) | undefined;
  /** Whether Reality Check mode is active */
  realityCheckMode?: boolean | undefined;
  /** Backend-computed Net Realizable Wealth (post-tax & exit load) */
  netRealizableValue?: number | undefined;
  /** Backend-computed estimated unrealized tax */
  estimatedTax?: number | undefined;
  /** Backend-computed Real Post-Tax XIRR (decimal) */
  realPostTaxXirr?: number | null | undefined;
  /** Backend-computed post-tax total value in INR */
  postTaxTotalValue?: number | undefined;
  /** Backend-computed post-tax XIRR (decimal) */
  postTaxXirr?: number | null | undefined;
}

const styles = StyleSheet.create({
  card: {
    backgroundColor: '#18181b',
    borderRadius: 16,
    padding: 20,
    borderWidth: 1,
    borderColor: '#27272a',
    marginBottom: 16,
  },
  headerRow: {
    flexDirection: 'row',
    justifyContent: 'space-between',
    alignItems: 'center',
    marginBottom: 6,
  },
  label: {
    fontSize: 13,
    fontWeight: '500',
    color: '#a1a1aa',
    textTransform: 'uppercase',
    letterSpacing: 0.5,
  },
  value: {
    fontSize: 32,
    fontWeight: '800',
    color: '#f4f4f5',
    marginBottom: 16,
  },
  subValueRow: {
    fontSize: 12,
    color: '#a1a1aa',
    marginTop: -10,
    marginBottom: 14,
  },
  metricsRow: {
    flexDirection: 'row',
    justifyContent: 'space-between',
    paddingTop: 14,
    borderTopWidth: 1,
    borderTopColor: '#27272a',
  },
  metricBlock: {
    flex: 1,
  },
  metricLabel: {
    fontSize: 12,
    color: '#71717a',
    marginBottom: 4,
  },
  metricValue: {
    fontSize: 15,
    fontWeight: '600',
    color: '#e4e4e7',
  },
  subMetricLabel: {
    fontSize: 11,
    color: '#a1a1aa',
    marginTop: 3,
  },
  positive: {
    color: '#22c55e',
  },
  negative: {
    color: '#ef4444',
  },
});

function resolveReturnPct(
  performanceMode: PerformanceMode | undefined,
  overallXirr: number | undefined,
  unrealizedGainPct: number
): number {
  if (performanceMode === 'XIRR' && overallXirr !== undefined) {
    return overallXirr * 100;
  }
  return unrealizedGainPct;
}

function resolveReturnLabel(
  performanceMode: PerformanceMode | undefined,
  overallXirr: number | undefined
): string {
  if (!performanceMode) return 'Total Gain / Loss';
  if (performanceMode === 'XIRR') {
    return overallXirr !== undefined ? 'Total Gain (XIRR)' : 'Total Gain (ABS)';
  }
  return 'Total Gain (ABS)';
}

function formatInrWhole(amount: number): string {
  return formatIndianRupee(amount, { compact: false, decimals: 0 });
}

function resolveDisplayedNetWorth(
  realityCheckMode: boolean | undefined,
  totalCurrentValue: number,
  netRealizableValue: number | undefined,
): { title: string; value: number } {
  if (realityCheckMode) {
    return {
      title: UI_LABELS.NET_REALIZABLE_WEALTH,
      value: netRealizableValue ?? totalCurrentValue,
    };
  }
  return { title: UI_LABELS.CURRENT_NET_WORTH, value: totalCurrentValue };
}

function resolveDisplayedReturn(props: NetWorthCardProps): {
  label: string;
  formatted: string;
  numericValue: number;
} {
  if (props.realityCheckMode && props.realPostTaxXirr !== undefined && props.realPostTaxXirr !== null) {
    return {
      label: UI_LABELS.REAL_POST_TAX_XIRR,
      formatted: `${formatPct(props.realPostTaxXirr * 100)}`,
      numericValue: props.realPostTaxXirr,
    };
  }
  const returnPct = resolveReturnPct(props.performanceMode, props.overallXirr, props.unrealizedGainPct);
  const label = resolveReturnLabel(props.performanceMode, props.overallXirr);
  if (props.performanceMode === 'XIRR' && props.overallXirr !== undefined) {
    return { label, formatted: formatPct(returnPct), numericValue: props.overallXirr };
  }
  const sign = props.unrealizedGain > 0 ? '+' : '';
  return {
    label,
    formatted: `${sign}${formatInrWhole(props.unrealizedGain)} (${formatPct(returnPct)})`,
    numericValue: props.unrealizedGain,
  };
}

function renderSubValueRow(props: NetWorthCardProps): React.ReactElement | null {
  if (props.realityCheckMode && props.estimatedTax !== undefined) {
    return (
      <Text style={styles.subValueRow}>
        Gross: {formatInrWhole(props.totalCurrentValue)} · Est. Tax: -{formatInrWhole(props.estimatedTax)}
      </Text>
    );
  }
  if (!props.realityCheckMode && typeof props.postTaxTotalValue === 'number') {
    return (
      <Text style={styles.subValueRow}>
        After-Tax: {formatInrWhole(props.postTaxTotalValue)}
      </Text>
    );
  }
  return null;
}

function renderPostTaxXirr(props: NetWorthCardProps): React.ReactElement | null {
  if (props.realityCheckMode || typeof props.postTaxXirr !== 'number' || Number.isNaN(props.postTaxXirr)) {
    return null;
  }
  return (
    <Text style={styles.subMetricLabel}>
      After-Tax XIRR: {formatPct(props.postTaxXirr * 100)}
    </Text>
  );
}

/**
 * Overview card showing total portfolio net worth, invested principal, and unrealized returns.
 *
 * @param props - Component properties {@link NetWorthCardProps}
 * @returns React Native element
 */
export function NetWorthCard(props: NetWorthCardProps): React.ReactElement {
  const { totalCurrentValue, totalInvestedCost, performanceMode, onTogglePerformanceMode } = props;
  const { title, value } = resolveDisplayedNetWorth(props.realityCheckMode, totalCurrentValue, props.netRealizableValue);
  const { label: returnLabel, formatted: gainFormatted, numericValue } = resolveDisplayedReturn(props);
  const gainStyle = numericValue >= 0 ? styles.positive : styles.negative;

  return (
    <View style={styles.card} testID="net-worth-card">
      <View style={styles.headerRow}>
        <Text style={styles.label}>{title}</Text>
        {performanceMode && onTogglePerformanceMode ? (
          <PerformanceModeToggle mode={performanceMode} onToggle={onTogglePerformanceMode} />
        ) : null}
      </View>
      <View>
        <Text style={styles.value}>{formatInrWhole(value)}</Text>
        {renderSubValueRow(props)}
      </View>

      <View style={styles.metricsRow}>
        <View style={styles.metricBlock}>
          <Text style={styles.metricLabel}>Invested Cost</Text>
          <Text style={styles.metricValue}>{formatInrWhole(totalInvestedCost)}</Text>
        </View>

        <View style={styles.metricBlock}>
          <Text style={styles.metricLabel}>{returnLabel}</Text>
          <Text style={[styles.metricValue, gainStyle]}>{gainFormatted}</Text>
          {renderPostTaxXirr(props)}
        </View>
      </View>
    </View>
  );
}
