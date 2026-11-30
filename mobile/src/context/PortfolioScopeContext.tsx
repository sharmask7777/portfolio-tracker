import { useState, useEffect, useCallback } from 'react';
import {
  DEFAULT_SCOPE_STORAGE_KEY,
  deserializeScope,
  serializeScope,
  type PortfolioScope,
  type UsePortfolioScopeResult,
} from '@portfolio/core-view';
import { secureStoreScopeStorageAdapter } from '../services/scope-storage-adapter';

let sharedScope: PortfolioScope = { type: 'consolidated' };
let hydrationStarted = false;
const listeners = new Set<(scope: PortfolioScope) => void>();

function notifyListeners(nextScope: PortfolioScope): void {
  sharedScope = nextScope;
  listeners.forEach((listener) => listener(nextScope));
}

function ensureHydrated(): void {
  if (hydrationStarted) return;
  hydrationStarted = true;
  const result = secureStoreScopeStorageAdapter.getItem(DEFAULT_SCOPE_STORAGE_KEY);
  if (result instanceof Promise) {
    result
      .then((stored) => {
        if (typeof stored === 'string') {
          notifyListeners(deserializeScope(stored));
        }
      })
      .catch(() => {});
  } else if (typeof result === 'string') {
    sharedScope = deserializeScope(result);
  }
}

function persistScopeToStorage(nextScope: PortfolioScope): void {
  notifyListeners(nextScope);
  void secureStoreScopeStorageAdapter.setItem(
    DEFAULT_SCOPE_STORAGE_KEY,
    serializeScope(nextScope)
  );
}

/**
 * Reads and subscribes to the shared portfolio scope state across all tabs.
 *
 * @returns Shared portfolio scope state and mutators
 */
export function useSharedPortfolioScope(): UsePortfolioScopeResult {
  const [scope, setScope] = useState<PortfolioScope>(() => {
    ensureHydrated();
    return sharedScope;
  });

  useEffect(() => {
    listeners.add(setScope);
    return () => {
      listeners.delete(setScope);
    };
  }, []);

  const setConsolidated = useCallback(
    () => persistScopeToStorage({ type: 'consolidated' }),
    []
  );

  const setMemberScope = useCallback(
    (profile: {
      readonly profileId: string;
      readonly pan?: string | undefined;
      readonly name?: string | undefined;
    }) => {
      persistScopeToStorage({
        type: 'member',
        profileId: profile.profileId,
        ...(profile.pan ? { pan: profile.pan } : {}),
        ...(profile.name ? { name: profile.name } : {}),
      });
    },
    []
  );

  const resetScope = useCallback(
    () => persistScopeToStorage({ type: 'consolidated' }),
    []
  );

  return {
    scope,
    isConsolidated: scope.type === 'consolidated',
    activeProfileId: scope.type === 'member' ? scope.profileId : null,
    activePan: scope.type === 'member' ? scope.pan : undefined,
    setConsolidated,
    setMemberScope,
    resetScope,
  };
}
