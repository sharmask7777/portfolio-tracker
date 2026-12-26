import React, { useState, useEffect } from 'react';
import {
  HISTORY_RANGE_PRESETS,
  filterHistoryByRange,
  formatDisplayDate,
  formatIndianRupee,
  sampleHistoryPoints,
  type HistoryRangePreset,
} from '@portfolio/core-view';
import api, { API_ENDPOINTS } from '../../api';
import type { HistoryPoint } from '../../types/generated/HistoryPoint';
import { HistoryChartArea } from './HistoryChartArea';

interface HistoryChartProps {
  portfolioId: string;
}

const formatDate = (str: string) => formatDisplayDate(str, { yearFormat: '2-digit', fallback: str });

export const HistoryChart: React.FC<HistoryChartProps> = ({ portfolioId }) => {
  const [selectedRange, setSelectedRange] = useState<HistoryRangePreset>('3M');
  const [historyData, setHistoryData] = useState<HistoryPoint[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const fetchHistory = async () => {
      if (!portfolioId) {
        setHistoryData([]);
        setLoading(false);
        return;
      }
      try {
        setLoading(true);
        setError(null);
        const response = await api.get(`${API_ENDPOINTS.PORTFOLIO}/${portfolioId}/history`);
        setHistoryData(Array.isArray(response.data) ? response.data : []);
      } catch (err) {
        console.error('Failed to fetch history:', err);
        setError('Failed to load history data. Please try again later.');
        setHistoryData([]);
      } finally {
        setLoading(false);
      }
    };
    fetchHistory();
  }, [portfolioId]);

  const filteredData = filterHistoryByRange(historyData, selectedRange);
  const sampledData = sampleHistoryPoints(filteredData, 300);
  const isTrueSingleSnapshot = historyData.length === 1 && sampledData.length === 1;
  const singlePoint = isTrueSingleSnapshot ? sampledData[0] : undefined;
  const emptyForRange = sampledData.length === 0 && historyData.length > 0 && selectedRange !== 'ALL';

  return (
    <div className="card" style={{ marginBottom: '1.5rem' }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: '1.5rem' }}>
        <h3 style={{ margin: 0 }}>Portfolio History</h3>
        <div className="segmented-control">
          {HISTORY_RANGE_PRESETS.map((range) => (
            <button
              key={range}
              className={selectedRange === range ? 'active' : ''}
              onClick={() => setSelectedRange(range)}
            >
              {range}
            </button>
          ))}
        </div>
      </div>
      <div className="chart-container" style={{ height: '350px' }}>
        {loading ? (
          <div style={{ height: '100%', display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
            <p style={{ color: 'var(--text-secondary)' }}>Loading history...</p>
          </div>
        ) : error ? (
          <div style={{ height: '100%', display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
            <p style={{ color: 'var(--danger-color)' }}>{error}</p>
          </div>
        ) : emptyForRange ? (
          <div style={{ height: '100%', display: 'flex', alignItems: 'center', justifyContent: 'center', flexDirection: 'column', gap: '0.75rem' }}>
            <p style={{ color: 'var(--text-secondary)', margin: 0, fontWeight: 500 }}>
              No snapshots in the last {selectedRange}.
            </p>
            <button
              type="button"
              className="btn btn-secondary"
              onClick={() => setSelectedRange('ALL')}
            >
              Show ALL history
            </button>
          </div>
        ) : sampledData.length === 0 ? (
          <div style={{ height: '100%', display: 'flex', alignItems: 'center', justifyContent: 'center', flexDirection: 'column', gap: '0.5rem' }}>
            <p style={{ color: 'var(--text-secondary)', margin: 0, fontWeight: 500 }}>No History Data</p>
            <p style={{ color: 'var(--text-secondary)', fontSize: '0.875rem', margin: 0 }}>Upload your portfolio to see growth over time.</p>
          </div>
        ) : singlePoint ? (
          <div style={{ height: '100%', display: 'flex', alignItems: 'center', justifyContent: 'center', flexDirection: 'column', gap: '0.5rem', textAlign: 'center' }}>
            <p style={{ color: 'var(--text-secondary)', margin: 0, fontSize: '0.8125rem', fontWeight: 600 }}>
              Baseline Snapshot · {formatDate(singlePoint.date)}
            </p>
            <p style={{ margin: 0, fontSize: '1.75rem', fontWeight: 700, color: 'var(--text-primary)' }}>
              {formatIndianRupee(singlePoint.value, { compact: false, decimals: 0 })}
            </p>
            <p style={{ color: 'var(--text-secondary)', fontSize: '0.875rem', margin: 0 }}>
              Invested: {formatIndianRupee(singlePoint.investedAmount, { compact: false, decimals: 0 })} · Growth curve appears after 2+ daily snapshots.
            </p>
          </div>
        ) : (
          <HistoryChartArea sampledData={sampledData} formatDate={formatDate} />
        )}
      </div>
    </div>
  );
};
