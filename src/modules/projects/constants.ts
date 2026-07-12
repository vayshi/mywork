import type { Priority, TaskStatus } from '@/types';

/** 任务状态中文标签 */
export const STATUS_LABELS: Record<TaskStatus, string> = {
  todo: '待办',
  in_progress: '进行中',
  done: '已完成',
  blocked: '阻塞',
  cancelled: '已取消',
};

/** 优先级排序（从低到高） */
export const PRIORITY_ORDER: Priority[] = ['low', 'normal', 'high', 'urgent'];

/** 优先级中文标签 */
export const PRIORITY_LABELS: Record<Priority, string> = {
  low: '低',
  normal: '普通',
  high: '高',
  urgent: '紧急',
};

/** 所有状态列表（按展示顺序） */
export const STATUS_LIST: TaskStatus[] = ['todo', 'in_progress', 'done', 'blocked', 'cancelled'];
