/// <reference types="vite/client" />

interface Window {
  /** Tauri IPC 桥接对象，由 Tauri 运行时注入 */
  __TAURI_INTERNALS__?: unknown;
  /** Tauri 全局 API（注入到 window 时可用） */
  __TAURI__?: unknown;
}
