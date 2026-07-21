import type { ModuleId } from '@/types';

interface NavItemData {
  id: ModuleId;
  label: string;
}

const navItems: NavItemData[] = [
  { id: 'dashboard',  label: '0. 工作台' },
  { id: 'projects',   label: '1. 项目计划' },
  { id: 'memory',     label: '2. 记忆库' },
  { id: 'skills',     label: '3. Skill 管理' },
  { id: 'writing',    label: '4. 写作室' },
  { id: 'online-docs',label: '5. 在线文档' },
  { id: 'review',     label: '6. 每日复盘' },
  { id: 'knowledge',  label: '7. 知识笔记' },
  { id: 'settings',   label: '环境设置' },
];

export default navItems;
