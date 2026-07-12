/**
 * 前端结构化日志工具。
 *
 * 开发模式（import.meta.env.DEV）：输出所有级别到 console。
 * 生产模式：仅输出 warn 和 error 级别（避免污染用户控制台，但保留错误可见性）。
 *
 * 日志格式：[级别] 消息
 * 便于 AI 解析 devtools console 输出。
 */

const isDev = import.meta.env.DEV;

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type LogArgs = any[];

export const logger = {
  /** 调试日志，仅开发模式输出 */
  debug: (...args: LogArgs): void => {
    if (isDev) console.debug('[debug]', ...args);
  },
  /** 信息日志，仅开发模式输出 */
  info: (...args: LogArgs): void => {
    if (isDev) console.info('[info]', ...args);
  },
  /** 警告日志，始终输出 */
  warn: (...args: LogArgs): void => {
    console.warn('[warn]', ...args);
  },
  /** 错误日志，始终输出（生产环境也保留，便于排障） */
  error: (...args: LogArgs): void => {
    console.error('[error]', ...args);
  },
};
