import { create } from 'zustand';
import type { ModuleId, DashboardFocusTarget } from '@/types';

interface AppStore {
  // ── Navigation ──
  activeModule: ModuleId;
  setActiveModule: (module: ModuleId) => void;

  // ── Global "Create Project" trigger ──
  // Incremented by Topbar / GlobalSearch to ask ProjectsModule to open its create form.
  createProjectSignal: number;
  triggerCreateProject: () => void;

  // ── Global "Project Deleted" trigger ──
  // Incremented by ProjectList after a project is deleted;
  // Dashboard widgets (WeekCalendar, ProjectsCard) listen to refresh data.
  projectDeletedSignal: number;
  triggerProjectDeleted: () => void;

  // ── Cross-module focus target (dashboard → other modules) ──
  // Set by dashboard cards when the user clicks a linked item;
  // target modules read it via useEffect and clear it after focusing.
  dashboardFocusTarget: DashboardFocusTarget | null;
  setDashboardFocusTarget: (t: DashboardFocusTarget | null) => void;
}

export const useAppStore = create<AppStore>((set) => ({
  // ── Navigation ──
  // Default landing page is the dashboard (Apex Dashboard integration).
  activeModule: 'dashboard',
  setActiveModule: (module) => set({ activeModule: module }),

  // ── Global "Create Project" trigger ──
  createProjectSignal: 0,
  triggerCreateProject: () => set((s) => ({ createProjectSignal: s.createProjectSignal + 1 })),

  // ── Global "Project Deleted" trigger ──
  projectDeletedSignal: 0,
  triggerProjectDeleted: () => set((s) => ({ projectDeletedSignal: s.projectDeletedSignal + 1 })),

  // ── Cross-module focus target ──
  dashboardFocusTarget: null,
  setDashboardFocusTarget: (t) => set({ dashboardFocusTarget: t }),
}));
