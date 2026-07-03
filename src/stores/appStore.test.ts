import { describe, it, expect } from 'vitest';
import { useAppStore } from '@/stores/appStore';

describe('AppStore', () => {
  it('should start with projects as default module', () => {
    const state = useAppStore.getState();
    expect(state.activeModule).toBe('projects');
  });

  it('should switch active module', () => {
    const { setActiveModule } = useAppStore.getState();
    setActiveModule('skills');
    expect(useAppStore.getState().activeModule).toBe('skills');

    setActiveModule('writing');
    expect(useAppStore.getState().activeModule).toBe('writing');
  });

  it('should set active project view', () => {
    const { setActiveProjectView } = useAppStore.getState();
    setActiveProjectView('kanban');
    expect(useAppStore.getState().activeProjectView).toBe('kanban');

    setActiveProjectView('list');
    expect(useAppStore.getState().activeProjectView).toBe('list');
  });

  it('should manage draggedCardId', () => {
    const { setDraggedCardId } = useAppStore.getState();
    expect(useAppStore.getState().draggedCardId).toBeNull();

    setDraggedCardId('card-123');
    expect(useAppStore.getState().draggedCardId).toBe('card-123');

    setDraggedCardId(null);
    expect(useAppStore.getState().draggedCardId).toBeNull();
  });
});
