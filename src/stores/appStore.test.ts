import { describe, it, expect } from 'vitest';
import { useAppStore } from '@/stores/appStore';

describe('AppStore', () => {
  it('should start with dashboard as default module', () => {
    const state = useAppStore.getState();
    expect(state.activeModule).toBe('dashboard');
  });

  it('should switch active module', () => {
    const { setActiveModule } = useAppStore.getState();
    setActiveModule('skills');
    expect(useAppStore.getState().activeModule).toBe('skills');

    setActiveModule('writing');
    expect(useAppStore.getState().activeModule).toBe('writing');
  });

  it('should trigger create project signal', () => {
    const { triggerCreateProject } = useAppStore.getState();
    const before = useAppStore.getState().createProjectSignal;
    triggerCreateProject();
    expect(useAppStore.getState().createProjectSignal).toBe(before + 1);
  });
});
