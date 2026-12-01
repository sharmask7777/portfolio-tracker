import React from 'react';
import { describe, it, expect, beforeEach, vi } from 'vitest';
import {
  setupReactHookDispatcher,
  resetHookState,
  render,
  screen,
  fireEvent,
  waitFor,
} from './test-harness';
import type { DashboardSummary } from '../services/portfolio-service';
import type { HistoryPoint } from '../types/generated';
import {
  calculateRealityCheckMetrics,
  DEFAULT_ASSUMPTIONS,
} from '../services/reality-check-service';
import { RealityCheckBanner } from '../components/Dashboard/RealityCheckBanner';

const { mockStorage, mockRouter } = vi.hoisted(() => ({
  mockStorage: new Map<string, string>(),
  mockRouter: {
    replace: vi.fn(),
    push: vi.fn(),
    back: vi.fn(),
  },
}));

vi.mock('expo-router', () => ({
  useRouter: () => mockRouter,
  Tabs: Object.assign(
    (props: Record<string, unknown>) => ({ type: 'Tabs', props }),
    { Screen: (props: Record<string, unknown>) => ({ type: 'Tabs.Screen', props }) },
  ),
}));

vi.mock('expo-secure-store', () => ({
  getItemAsync: vi.fn(async (key: string): Promise<string | null> => {
    return mockStorage.get(key) ?? null;
  }),
  setItemAsync: vi.fn(async (key: string, value: string): Promise<void> => {
    mockStorage.set(key, value);
  }),
  deleteItemAsync: vi.fn(async (key: string): Promise<void> => {
    mockStorage.delete(key);
  }),
}));

vi.mock('expo-local-authentication', () => ({
  hasHardwareAsync: vi.fn().mockResolvedValue(true),
  isEnrolledAsync: vi.fn().mockResolvedValue(true),
  authenticateAsync: vi.fn().mockResolvedValue({ success: true }),
}));

vi.mock('expo-sqlite', () => ({
  openDatabaseAsync: vi.fn(),
}));

vi.mock('expo-document-picker', () => ({
  getDocumentAsync: vi.fn(),
}));

vi.mock('expo-camera', () => ({
  CameraView: (props: Record<string, unknown>) => ({ type: 'CameraView', props }),
  useCameraPermissions: () => [{ granted: false }, vi.fn()],
}));

vi.mock('react-native-svg', () => {
  const SvgMock = (props: Record<string, unknown>) => ({ type: 'Svg', props });
  return {
    __esModule: true,
    default: SvgMock,
    Svg: SvgMock,
    Rect: (props: Record<string, unknown>) => ({ type: 'Rect', props }),
    Text: (props: Record<string, unknown>) => ({ type: 'Text', props }),
    TSpan: (props: Record<string, unknown>) => ({ type: 'TSpan', props }),
    G: (props: Record<string, unknown>) => ({ type: 'G', props }),
    Path: (props: Record<string, unknown>) => ({ type: 'Path', props }),
    Defs: (props: Record<string, unknown>) => ({ type: 'Defs', props }),
    Pattern: (props: Record<string, unknown>) => ({ type: 'Pattern', props }),
    Line: (props: Record<string, unknown>) => ({ type: 'Line', props }),
    Circle: (props: Record<string, unknown>) => ({ type: 'Circle', props }),
    LinearGradient: (props: Record<string, unknown>) => ({ type: 'LinearGradient', props }),
    Stop: (props: Record<string, unknown>) => ({ type: 'Stop', props }),
  };
});

vi.mock('lucide-react-native', () => ({
  LayoutDashboard: (props: Record<string, unknown>) => ({ type: 'LayoutDashboard', props }),
  Briefcase: (props: Record<string, unknown>) => ({ type: 'Briefcase', props }),
  PieChart: (props: Record<string, unknown>) => ({ type: 'PieChart', props }),
  UploadCloud: (props: Record<string, unknown>) => ({ type: 'UploadCloud', props }),
  Settings: (props: Record<string, unknown>) => ({ type: 'Settings', props }),
  ReceiptIndianRupee: (props: Record<string, unknown>) => ({ type: 'ReceiptIndianRupee', props }),
  Users: (props: Record<string, unknown>) => ({ type: 'Users', props }),
  Zap: (props: Record<string, unknown>) => ({ type: 'Zap', props }),
  SlidersHorizontal: (props: Record<string, unknown>) => ({ type: 'SlidersHorizontal', props }),
  TrendingUp: (props: Record<string, unknown>) => ({ type: 'TrendingUp', props }),
  TrendingDown: (props: Record<string, unknown>) => ({ type: 'TrendingDown', props }),
  ShieldAlert: (props: Record<string, unknown>) => ({ type: 'ShieldAlert', props }),
  Calendar: (props: Record<string, unknown>) => ({ type: 'Calendar', props }),
  Info: (props: Record<string, unknown>) => ({ type: 'Info', props }),
  BarChart2: (props: Record<string, unknown>) => ({ type: 'BarChart2', props }),
  Check: (props: Record<string, unknown>) => ({ type: 'Check', props }),
  X: (props: Record<string, unknown>) => ({ type: 'X', props }),
}));

vi.mock('react-native', () => ({
  StyleSheet: { create: (s: Record<string, unknown>) => s, hairlineWidth: 1 },
  View: (props: Record<string, unknown>) => ({ type: 'View', props }),
  KeyboardAvoidingView: (props: Record<string, unknown>) => ({ type: 'KeyboardAvoidingView', props }),
  Text: (props: Record<string, unknown>) => ({ type: 'Text', props }),
  ScrollView: (props: Record<string, unknown>) => ({ type: 'ScrollView', props }),
  TextInput: (props: Record<string, unknown>) => ({ type: 'TextInput', props }),
  TouchableOpacity: (props: Record<string, unknown>) => ({ type: 'TouchableOpacity', props }),
  ActivityIndicator: (props: Record<string, unknown>) => ({ type: 'ActivityIndicator', props }),
  RefreshControl: (props: Record<string, unknown>) => ({ type: 'RefreshControl', props }),
  Modal: (props: Record<string, unknown>) => ({ type: 'Modal', props }),
  PanResponder: { create: (c: Record<string, unknown>) => ({ panHandlers: c }) },
  Alert: { alert: vi.fn() },
  Platform: { OS: 'ios', select: (s: Record<string, unknown>) => s['ios'] },
}));

const mockSyntheticDashboardSummary: DashboardSummary = {
  totalCurrentValue: 1200000,
  totalInvestedCost: 1000000,
  unrealizedGain: 200000,
  unrealizedGainPct: 20,
  dayGain: 15000,
  dayGainPct: 1.25,
  assetAllocation: [
    { name: 'Equity', amount: 900000, percentage: 75, color: '#3b82f6' },
    { name: 'Debt', amount: 300000, percentage: 25, color: '#10b981' },
  ],
  holdingsCount: 5,
  lastUpdated: '2026-11-20',
  isOfflineFallback: false,
};

const mockSyntheticHistoryPoints: HistoryPoint[] = [
  {
    date: '2026-01-01',
    value: 1000000,
    investedAmount: 900000,
    unrealizedGain: 100000,
    gainPercentage: 11.11,
    isAth: false,
    athValue: 1000000,
    drawdownPercentage: 0,
  },
  {
    date: '2026-06-01',
    value: 1100000,
    investedAmount: 950000,
    unrealizedGain: 150000,
    gainPercentage: 15.79,
    isAth: false,
    athValue: 1100000,
    drawdownPercentage: 0,
  },
  {
    date: '2026-11-20',
    value: 1200000,
    investedAmount: 1000000,
    unrealizedGain: 200000,
    gainPercentage: 20,
    isAth: true,
    athValue: 1200000,
    drawdownPercentage: 0,
  },
];

vi.mock('../../src/services/history-service', () => ({
  getCachedPortfolioHistory: vi.fn(async () => mockSyntheticHistoryPoints),
  syncPortfolioHistoryFromServer: vi.fn(async () => undefined),
}));

vi.mock('../../src/services/portfolio-service', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../src/services/portfolio-service')>();
  return {
    ...actual,
    getDashboardSummary: vi.fn(async () => mockSyntheticDashboardSummary),
  };
});

import DashboardScreen from '../../app/(tabs)/index';

describe('Maestro Flow 07: Reality Check & Historical Valuation Simulation', () => {
  beforeEach(() => {
    mockStorage.clear();
    vi.clearAllMocks();
    resetHookState();
    setupReactHookDispatcher();
  });

  it('validates Reality Check toggle, drag waterfall calculation, and assumptions modal', async () => {
    render(() => <DashboardScreen />);

    // 1. Initial dashboard rendering with net worth and reality check mode toggle
    await waitFor(() => {
      expect(screen.getByText('Dashboard')).toBeDefined();
      expect(screen.getByTestId('net-worth-card')).toBeDefined();
      expect(screen.getByTestId('reality-check-mode-toggle-card')).toBeDefined();
      expect(screen.queryByTestId('reality-check-banner')).toBeNull();
    });

    // 2. Toggle Reality Check mode ON
    const realityToggleBtn = screen.getByTestId('reality-check-toggle-reality');
    fireEvent.press(realityToggleBtn);

    // 3. Reality Check Banner appears with Fisher equation waterfall drag
    await waitFor(() => {
      expect(screen.getByTestId('reality-check-banner')).toBeDefined();
      expect(screen.getByText('Reality Check Teardown')).toBeDefined();
      expect(screen.getByText('Drag Waterfall')).toBeDefined();
    });

    // 4. Open Assumptions customization modal
    const assumptionsBtn = screen.getByTestId('reality-check-assumptions-button');
    fireEvent.press(assumptionsBtn);

    await waitFor(() => {
      expect(screen.getByTestId('assumptions-modal')).toBeDefined();
      expect(screen.getByText('Reality Check Assumptions')).toBeDefined();
      expect(screen.getByTestId('assumptions-apply-button')).toBeDefined();
    });

    // 5. Apply assumptions
    const applyBtn = screen.getByTestId('assumptions-apply-button');
    fireEvent.press(applyBtn);

    // 6. Modal closes and banner remains active
    await waitFor(() => {
      expect(screen.getByTestId('assumptions-modal').props['visible']).toBe(false);
      expect(screen.getByTestId('reality-check-banner')).toBeDefined();
    });
  });

  it('validates SVG historical valuation chart checkpoints and range switching', async () => {
    render(() => <DashboardScreen />);

    await waitFor(() => {
      expect(screen.getByTestId('historical-trend-chart')).toBeDefined();
      expect(screen.getByText('Valuation Trend & Checkpoints')).toBeDefined();
      expect(screen.getByTestId('ath-badge')).toBeDefined();
    });

    // Test range switcher buttons
    const range1Y = screen.getByTestId('range-button-1Y');
    fireEvent.press(range1Y);

    const range6M = screen.getByTestId('range-button-6M');
    fireEvent.press(range6M);

    const rangeAll = screen.getByTestId('range-button-ALL');
    fireEvent.press(rangeAll);
  });

  it('validates interactive chart scrubbing, scrub hairline, pinned tooltip card with exact values, and reset probe action', async () => {
    render(() => <DashboardScreen />);

    // 1. Initial render shows chart, tooltip with latest values, and no hairline/reset button
    await waitFor(() => {
      expect(screen.getByTestId('historical-trend-chart')).toBeDefined();
      expect(screen.getByTestId('chart-svg-canvas')).toBeDefined();
      expect(screen.getByTestId('checkpoint-tooltip-card')).toBeDefined();
      expect(screen.queryByTestId('scrub-hairline')).toBeNull();
      expect(screen.queryByTestId('reset-probe-button')).toBeNull();
    });

    // 2. Simulate scrub gesture (onPanResponderGrant) on chart canvas
    const canvas = screen.getByTestId('chart-svg-canvas');
    const onGrant = canvas.props['onPanResponderGrant'] as (e: unknown) => void;
    expect(typeof onGrant).toBe('function');

    onGrant({
      nativeEvent: {
        locationX: 25,
        touches: [{ pageX: 25, pageY: 50, locationX: 25 }],
      },
    });

    // 3. Assert scrub hairline is rendered, pinned tooltip card is visible with exact values for probed checkpoint
    await waitFor(() => {
      expect(screen.getByTestId('scrub-hairline')).toBeDefined();
      expect(screen.getByTestId('reset-probe-button')).toBeDefined();
      expect(screen.getByText('Valuation')).toBeDefined();
      expect(screen.getByText('₹10,00,000')).toBeDefined();
      expect(screen.getByText('Invested')).toBeDefined();
      expect(screen.getByText('₹9,00,000')).toBeDefined();
      expect(screen.getByText('+11.1%')).toBeDefined();
    });

    // 4. Scrub/move across canvas to next checkpoint
    const onMove = canvas.props['onPanResponderMove'] as (e: unknown) => void;
    expect(typeof onMove).toBe('function');

    onMove({
      nativeEvent: {
        locationX: 165,
        touches: [{ pageX: 165, pageY: 50, locationX: 165 }],
      },
    });

    await waitFor(() => {
      expect(screen.getByText('₹11,00,000')).toBeDefined();
      expect(screen.getByText('₹9,50,000')).toBeDefined();
      expect(screen.getByText('+15.8%')).toBeDefined();
    });

    // 5. Tap Reset to Latest button
    const resetBtn = screen.getByTestId('reset-probe-button');
    fireEvent.press(resetBtn);

    // 6. Assert hairline is removed, probe unpinned, and values return to latest ATH checkpoint
    await waitFor(() => {
      expect(screen.queryByTestId('scrub-hairline')).toBeNull();
      expect(screen.queryByTestId('reset-probe-button')).toBeNull();
      expect(screen.getByText('₹12,00,000')).toBeDefined();
      expect(screen.getByTestId('ath-badge')).toBeDefined();
      expect(screen.getByText('All-Time High')).toBeDefined();
    });
  });

  it('validates mathematical Fisher equation invariant: Real <= Post-Tax <= Nominal', () => {
    const result = calculateRealityCheckMetrics({
      currentValue: 1200000,
      investedCost: 1000000,
      nominalReturn: 0.20,
      assumptions: DEFAULT_ASSUMPTIONS,
    });

    expect(result.invariantHolds).toBe(true);
    expect(result.realPostTaxReturn).toBeLessThanOrEqual(result.postTaxReturn);
    expect(result.postTaxReturn).toBeLessThanOrEqual(result.nominalReturn);
    expect(result.inflationDrag).toBeGreaterThan(0);
    expect(result.taxDrag).toBeGreaterThan(0);
  });

  it('renders canonical backend DragDecompositionDto stages for positive, zero-drag, and negative real XIRR', () => {
    render(() => (
      <RealityCheckBanner
        nominalValue={1200000}
        investedCost={1000000}
        nominalReturnPct={0.18}
        assumptions={DEFAULT_ASSUMPTIONS}
        drags={{
          nominalXirr: 0.18,
          postTaxXirr: 0.1488,
          debtDrag: 0,
          equityDrag: 0.03,
          cessAndOtherDrag: 0.0012,
          inflationDrag: 0.0588,
          totalTaxDrag: 0.0312,
          totalOverallDrag: 0.09,
          realPostTaxXirr: 0.09,
          benchmarkSpread: 0.045,
          postTaxValue: 1160000,
          purchasingPowerValue: 975000,
          purchasingPowerLoss: 225000,
          stages: [
            { step: 1, key: 'nominal', label: 'Gross Nominal', rate: 0.18, drag: 0, description: 'Nominal' },
            { step: 2, key: 'debt_tax', label: 'Sec 50AA Debt Drag', rate: 0.18, drag: 0, description: 'Debt' },
            { step: 3, key: 'equity_tax', label: 'Sec 112A/111A Equity Drag', rate: 0.15, drag: 0.03, description: 'Equity' },
            { step: 4, key: 'cess', label: '4% Cess Drag', rate: 0.1488, drag: 0.0012, description: 'Cess' },
            { step: 5, key: 'inflation', label: 'CPI Inflation Drag', rate: 0.09, drag: 0.0588, description: 'CPI' },
            { step: 6, key: 'real', label: 'Real Purchasing XIRR', rate: 0.09, drag: 0.09, description: 'Real' },
          ],
        }}
      />
    ));

    expect(screen.getByText('+18.00%')).toBeDefined();
    expect(screen.getByText('0.00%')).toBeDefined();
    expect(screen.getByText('-3.00%')).toBeDefined();
    expect(screen.getByText('-5.88%')).toBeDefined();
    expect(screen.getByText('+9.00%')).toBeDefined();
    expect(screen.getByText('Safe-Asset Spread (vs 6.5% FD minus 30% tax & 6% CPI):')).toBeDefined();

    render(() => (
      <RealityCheckBanner
        nominalValue={1020000}
        investedCost={1000000}
        nominalReturnPct={0.04}
        assumptions={DEFAULT_ASSUMPTIONS}
        drags={{
          nominalXirr: 0.04,
          postTaxXirr: 0.035,
          debtDrag: 0.005,
          equityDrag: 0,
          cessAndOtherDrag: 0,
          inflationDrag: 0.06,
          totalTaxDrag: 0.005,
          totalOverallDrag: 0.065,
          realPostTaxXirr: -0.025,
          benchmarkSpread: -0.04,
          postTaxValue: 1015000,
          purchasingPowerValue: 850000,
          purchasingPowerLoss: 170000,
          stages: [
            { step: 1, key: 'nominal', label: 'Gross Nominal', rate: 0.04, drag: 0, description: 'Nominal' },
            { step: 2, key: 'debt_tax', label: 'Sec 50AA Debt Drag', rate: 0.035, drag: 0.005, description: 'Debt' },
            { step: 3, key: 'equity_tax', label: 'Sec 112A/111A Equity Drag', rate: 0.035, drag: 0, description: 'Equity' },
            { step: 4, key: 'cess', label: '4% Cess Drag', rate: 0.035, drag: 0, description: 'Cess' },
            { step: 5, key: 'inflation', label: 'CPI Inflation Drag', rate: -0.025, drag: 0.06, description: 'CPI' },
            { step: 6, key: 'real', label: 'Real Purchasing XIRR', rate: -0.025, drag: 0.065, description: 'Real' },
          ],
        }}
      />
    ));

    expect(screen.getByText('-2.50%')).toBeDefined();
  });
});
