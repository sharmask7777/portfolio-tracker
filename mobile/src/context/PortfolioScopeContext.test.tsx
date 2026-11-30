import React from 'react';
import { Text, TouchableOpacity, View } from 'react-native';
import { describe, it, expect, vi, beforeEach } from 'vitest';
import {
  setupReactHookDispatcher,
  resetHookState,
  render,
  fireEvent,
  screen,
} from '../e2e/test-harness';
import { useSharedPortfolioScope } from './PortfolioScopeContext';

vi.mock('../services/scope-storage-adapter', () => ({
  secureStoreScopeStorageAdapter: {
    getItem: vi.fn().mockResolvedValue(null),
    setItem: vi.fn().mockResolvedValue(undefined),
    removeItem: vi.fn().mockResolvedValue(undefined),
  },
}));

function TabA() {
  const { activeProfileId, activePan, setMemberScope, setConsolidated, resetScope } =
    useSharedPortfolioScope();
  return (
    <View>
      <Text testID="tab-a-scope">{activeProfileId ?? 'consolidated'}</Text>
      <Text testID="tab-a-pan">{activePan ?? 'none'}</Text>
      <TouchableOpacity
        testID="select-pan-btn"
        onPress={() => setMemberScope({ profileId: 'member-1', pan: 'ABCDE1234F', name: 'Aarav' })}
      >
        <Text>Select PAN</Text>
      </TouchableOpacity>
      <TouchableOpacity testID="set-consolidated-btn" onPress={() => setConsolidated()}>
        <Text>Consolidated</Text>
      </TouchableOpacity>
      <TouchableOpacity testID="reset-scope-btn" onPress={() => resetScope()}>
        <Text>Reset</Text>
      </TouchableOpacity>
    </View>
  );
}

function TabB() {
  const { activeProfileId, isConsolidated } = useSharedPortfolioScope();
  return (
    <View>
      <Text testID="tab-b-scope">{activeProfileId ?? 'consolidated'}</Text>
      <Text testID="tab-b-consolidated">{String(isConsolidated)}</Text>
    </View>
  );
}

describe('PortfolioScopeContext', () => {
  beforeEach(() => {
    setupReactHookDispatcher();
    resetHookState();
  });

  it('synchronizes selected PAN scope across sibling tabs immediately', () => {
    render(() => (
      <View>
        <TabA />
        <TabB />
      </View>
    ));

    expect(screen.getByTestId('tab-a-scope').props['children']).toBe('consolidated');
    expect(screen.getByTestId('tab-b-scope').props['children']).toBe('consolidated');

    fireEvent.press(screen.getByTestId('select-pan-btn'));

    expect(screen.getByTestId('tab-a-scope').props['children']).toBe('member-1');
    expect(screen.getByTestId('tab-b-scope').props['children']).toBe('member-1');
    expect(screen.getByTestId('tab-a-pan').props['children']).toBe('ABCDE1234F');
    expect(screen.getByTestId('tab-b-consolidated').props['children']).toBe('false');

    fireEvent.press(screen.getByTestId('set-consolidated-btn'));
    expect(screen.getByTestId('tab-a-scope').props['children']).toBe('consolidated');
    expect(screen.getByTestId('tab-b-scope').props['children']).toBe('consolidated');

    fireEvent.press(screen.getByTestId('select-pan-btn'));
    expect(screen.getByTestId('tab-a-scope').props['children']).toBe('member-1');

    fireEvent.press(screen.getByTestId('reset-scope-btn'));
    expect(screen.getByTestId('tab-a-scope').props['children']).toBe('consolidated');
  });
});
