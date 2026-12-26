import React, { useMemo } from 'react';
import { User, Edit2, Users, Trash2 } from 'lucide-react';
import { computeCorpusSharePct, computeScopeBreakdowns } from '@portfolio/core-view';
import type { PanBreakdownDto } from '../../types/generated/PanBreakdownDto';

export interface ManagedProfile {
  id: string;
  name: string;
  pan: string;
  taxSlab?: number;
}

export interface FamilySelectorProps {
  profiles: ManagedProfile[];
  selectedProfileId: string | null;
  onSelect: (id: string | null) => void;
  onRename: (profile: ManagedProfile) => void;
  onDelete?: (profile: ManagedProfile) => void;
  panBreakdowns?: PanBreakdownDto[] | undefined;
  totalFolios?: number | undefined;
}

export const FamilySelector: React.FC<FamilySelectorProps> = ({ 
  profiles, 
  selectedProfileId, 
  onSelect,
  onRename,
  onDelete,
  panBreakdowns,
  totalFolios
}) => {
  const {
    totalValuation,
    breakdownByPan,
    totalFolioCount: totalCount,
    uniquePanCount,
  } = useMemo(
    () => computeScopeBreakdowns(panBreakdowns, profiles, totalFolios),
    [panBreakdowns, profiles, totalFolios]
  );

  return (
    <div className="family-selector-container">
      <button
        className={`chip ${selectedProfileId === null ? 'active' : ''}`}
        onClick={() => onSelect(null)}
        style={{
          display: 'flex',
          alignItems: 'center',
          gap: '0.5rem',
          padding: '0.5rem 1rem',
          borderRadius: '100px',
          border: '1px solid var(--border-color)',
          background: selectedProfileId === null ? 'var(--accent-color)' : 'var(--bg-secondary)',
          color: selectedProfileId === null ? 'var(--bg-primary)' : 'var(--text-primary)',
          cursor: 'pointer',
          whiteSpace: 'nowrap',
          transition: 'all 0.2s'
        }}
      >
        <Users size={16} />
        <span>Consolidated Family</span>
        {uniquePanCount > 0 && (
          <span
            className="badge badge-slab"
            style={{
              fontSize: '0.7rem',
              padding: '1px 6px',
              borderRadius: '999px',
              backgroundColor: selectedProfileId === null ? 'rgba(255, 255, 255, 0.25)' : 'var(--border-color)',
              color: 'inherit'
            }}
            title={`${uniquePanCount} PANs${totalCount !== undefined ? ` • ${totalCount} Folios` : ''}`}
          >
            {uniquePanCount} PANs{totalCount !== undefined ? ` • ${totalCount} Folios` : ''}
          </span>
        )}
      </button>

      {profiles.map((profile) => {
        const panKey = profile.pan ? profile.pan.trim().toUpperCase() : '';
        const breakdown = panKey ? breakdownByPan.get(panKey) : undefined;
        const corpusShare = computeCorpusSharePct(breakdown, totalValuation);

        return (
          <div key={profile.id} style={{ position: 'relative', display: 'flex', alignItems: 'center' }}>
            <button
              className={`chip ${selectedProfileId === profile.id ? 'active' : ''}`}
              onClick={() => onSelect(profile.id)}
              style={{
                display: 'flex',
                alignItems: 'center',
                gap: '0.5rem',
                padding: '0.5rem 1rem',
                paddingRight: onDelete ? '3.75rem' : '2.5rem',
                borderRadius: '100px',
                border: '1px solid var(--border-color)',
                background: selectedProfileId === profile.id ? 'var(--accent-color)' : 'var(--bg-secondary)',
                color: selectedProfileId === profile.id ? 'var(--bg-primary)' : 'var(--text-primary)',
                cursor: 'pointer',
                whiteSpace: 'nowrap',
                transition: 'all 0.2s'
              }}
            >
              <User size={16} />
              <span>{profile.name}</span>
              {profile.pan && (
                <span
                  className="badge badge-slab"
                  style={{
                    fontSize: '0.7rem',
                    padding: '1px 5px',
                    borderRadius: '4px',
                    backgroundColor: selectedProfileId === profile.id ? 'rgba(255, 255, 255, 0.2)' : 'var(--border-color)',
                    color: 'inherit'
                  }}
                  title={`PAN: ${profile.pan}`}
                >
                  {profile.pan}
                </span>
              )}
              {corpusShare !== null && (
                <span
                  className="badge badge-slab"
                  style={{
                    fontSize: '0.7rem',
                    padding: '1px 5px',
                    borderRadius: '999px',
                    backgroundColor: selectedProfileId === profile.id ? 'rgba(255, 255, 255, 0.25)' : 'var(--border-color)',
                    color: 'inherit'
                  }}
                  title={`${corpusShare}% of corpus`}
                >
                  {corpusShare}% of corpus
                </span>
              )}
            </button>
            <div style={{ position: 'absolute', right: '0.5rem', display: 'flex', alignItems: 'center', gap: '2px' }}>
              <button
                onClick={(e) => {
                  e.stopPropagation();
                  onRename(profile);
                }}
                style={{
                  background: 'transparent',
                  border: 'none',
                  cursor: 'pointer',
                  color: selectedProfileId === profile.id ? 'var(--bg-primary)' : 'var(--text-secondary)',
                  padding: '0.2rem',
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'center'
                }}
                title="Rename Profile"
              >
                <Edit2 size={12} />
              </button>
              {onDelete && (
                <button
                  onClick={(e) => {
                    e.stopPropagation();
                    onDelete(profile);
                  }}
                  style={{
                    background: 'transparent',
                    border: 'none',
                    cursor: 'pointer',
                    color: selectedProfileId === profile.id ? 'var(--bg-primary)' : 'var(--danger-color, #ef4444)',
                    padding: '0.2rem',
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'center'
                  }}
                  title="Delete Profile"
                >
                  <Trash2 size={12} />
                </button>
              )}
            </div>
          </div>
        );
      })}
    </div>
  );
};
