import type { ModuleId } from '@/types';

interface NavItemData {
  id: ModuleId;
  label: string;
}

const navItems: NavItemData[] = [
  { id: 'projects',   label: '1. 项目计划' },
  { id: 'skills',     label: '2. Skill 管理' },
  { id: 'writing',    label: '3. 写作室' },
  { id: 'online-docs',label: '4. 在线文档' },
  { id: 'review',     label: '5. 每日复盘' },
  { id: 'settings',   label: '环境设置' },
];

export default navItems;
