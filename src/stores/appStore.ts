import { create } from 'zustand';
import type { ModuleId, KanbanColumn } from '@/types';

interface AppStore {
  // ── Navigation ──
  activeModule: ModuleId;
  setActiveModule: (module: ModuleId) => void;

  // ── Project Sub-Views ──
  activeProjectView: 'list' | 'detail' | 'kanban' | 'today' | 'overdue';
  setActiveProjectView: (view: 'list' | 'detail' | 'kanban' | 'today' | 'overdue') => void;

  // ── Kanban Drag ──
  draggedCardId: string | null;
  setDraggedCardId: (id: string | null) => void;

  // ── Global "Create Project" trigger ──
  // Incremented by Topbar / GlobalSearch to ask ProjectsModule to open its create form.
  createProjectSignal: number;
  triggerCreateProject: () => void;
}

export const useAppStore = create<AppStore>((set) => ({
  // ── Navigation ──
  activeModule: 'projects',
  setActiveModule: (module) => set({ activeModule: module }),

  // ── Project Sub-Views ──
  activeProjectView: 'list',
  setActiveProjectView: (view) => set({ activeProjectView: view }),

  // ── Kanban Drag ──
  draggedCardId: null,
  setDraggedCardId: (id) => set({ draggedCardId: id }),

  // ── Global "Create Project" trigger ──
  createProjectSignal: 0,
  triggerCreateProject: () => set((s) => ({ createProjectSignal: s.createProjectSignal + 1 })),
}));
