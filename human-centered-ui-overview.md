# 其他板块 · 人性化 UI 优化

基于「安全 / 真实 / 尊重」三条人性化设计原则，对 projects、dashboard 之外的板块做了共情式交互优化。
设计令牌（oklch、暗色、`:focus-visible`、骨架屏）已较现代，故重点是**把共情式交互模式真正落到各板块**，而非重建令牌。

## 原则一 · 安全（不丢失）
- **新增可复用 `ConfirmDialog` 原语**（`components/common/ConfirmDialog.tsx`，5 例冒烟测试全绿）
  - Portal 渲染；`role="alertdialog"` + `aria-modal`；打开即聚焦（danger 时聚焦「取消」防误触）；
    `Esc` 关闭、点遮罩关闭、`Tab` 焦点陷阱；`danger` 用 error 色 + ⚠️ 图标。
- 给两处**原本零防护的破坏性操作**接入确认：
  - 在线文档：删书签不再瞬间消失，先确认；删除后补 `✅ 书签已删除` 反馈；新增/更新补成功 toast。
  - 技能：删分类先确认（提示其下 Skill 将归入「未分类」）。
- 佐证：原 `handleDelete` 直接 `await deleteBookmark(id)` 无确认——是真实的数据丢失隐患。

## 原则二 · 真实（有反馈）
- **复盘编辑器**：补保存状态指示器「保存中…（转圈）/ ✓ 已保存 / 自动保存开启」。原「未保存」是静默消失的，用户无法确认写作是否被记住。
- **写作编辑器**：保存成功后显示瞬态「✓ 已保存」，保留原有「未保存」脏标记，常驻「已自动保存」基线状态。
- **在线文档 iframe**：外部页面加载期间显示居中 spinner + 「正在加载页面…」，等待不再无响应。

## 原则三 · 尊重（包容）
- **`prefers-reduced-motion` 全局降级**（`global.css`）：开启「减少动态效果」的用户关闭所有非必要动画/过渡，避免眩晕；信息不依赖动效传递。
- **技能编辑弹窗**补 `role="dialog"` + `Esc` 关闭 + `autoFocus` 文本框（可达性）。
- **空状态从死胡同改为引导式**：复盘树（「点击上方生成今日模板」）、在线文档（收藏第一个页面）、写作欢迎语，均给出下一步动作而非空白。
- **微文案人性化**：错误/成功提示用平实中文，不堆技术术语。

## 验证
| 检查 | 结果 |
|------|------|
| `tsc --noEmit` | ✅ 0 错误 |
| 测试（skills/online-docs/concierge/projects/dashboard/common） | ✅ 42/42（含新增 ConfirmDialog 5 例）|
| 新增依赖 | 无（ConfirmDialog 仅用 react-dom `createPortal`）|

## 改动清单
- 新增 `src/components/common/ConfirmDialog.tsx` + `.test.tsx`；`components/common/index.ts` 导出
- `global.css`：reduced-motion 媒体查询
- `app.css`：`.modal-*` 弹窗样式
- `online-docs/`：删书签确认 + 成功反馈 + 空状态 + iframe spinner
- `skills/`：删分类确认 + 编辑弹窗 a11y
- `review/`：保存状态指示器 + 空状态引导
- `writing/`：保存成功瞬态反馈
- `docs/sdd/06-module-specs.md`：记录 ConfirmDialog 原语
