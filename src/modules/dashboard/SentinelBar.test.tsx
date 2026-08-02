import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor, act } from '@testing-library/react';
import SentinelBar from '@/modules/dashboard/SentinelBar';
import { NotifyProvider } from '@/hooks/useNotify';
import type { RiskFinding, SentinelReport } from '@/types';

const mockGetRiskFindings = vi.fn();
const mockDismissFinding = vi.fn();
const mockRescanSentinel = vi.fn();
const mockGetSentinelEnabled = vi.fn();
const mockSetSentinelEnabled = vi.fn();
const mockGetSentinelReport = vi.fn();
const mockApplySentinelSuggestion = vi.fn();
const mockListen = vi.fn();

vi.mock('@/services/tauri', () => ({
  getRiskFindings: () => mockGetRiskFindings(),
  getSentinelReport: () => mockGetSentinelReport(),
  dismissFinding: (...args: unknown[]) => mockDismissFinding(...args),
  rescanSentinel: (...args: unknown[]) => mockRescanSentinel(...args),
  getSentinelEnabled: () => mockGetSentinelEnabled(),
  setSentinelEnabled: (...args: unknown[]) => mockSetSentinelEnabled(...args),
  applySentinelSuggestion: (...args: unknown[]) => mockApplySentinelSuggestion(...args),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: (...args: unknown[]) => mockListen(...args),
}));

vi.mock('@/hooks/useNotify', () => {
  const stableNotify = vi.fn();
  return {
    useNotify: () => ({ notify: stableNotify }),
    NotifyProvider: ({ children }: { children: React.ReactNode }) => children,
  };
});

/** 渲染 SentinelBar 并包裹 NotifyProvider */
function renderSentinelBar() {
  return render(
    <NotifyProvider>
      <SentinelBar />
    </NotifyProvider>,
  );
}

/** 构造测试用 RiskFinding */
function makeFinding(overrides: Partial<RiskFinding> = {}): RiskFinding {
  return {
    id: 'f1',
    project_id: 'p1',
    project_title: '项目A',
    risk_type: 'overdue',
    severity: 'high',
    title: '任务逾期',
    detail: '已超过截止日期',
    task_id: 'ts1',
    created_at: '2026-07-15T00:00:00',
    ...overrides,
  };
}

describe('SentinelBar', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockGetSentinelEnabled.mockResolvedValue(false);
    mockGetRiskFindings.mockResolvedValue([]);
    mockDismissFinding.mockResolvedValue(undefined);
    mockRescanSentinel.mockResolvedValue(undefined);
    mockSetSentinelEnabled.mockResolvedValue(undefined);
    mockGetSentinelReport.mockResolvedValue(null);
    mockApplySentinelSuggestion.mockResolvedValue(undefined);
    mockListen.mockResolvedValue(() => {});
  });

  it('renders disabled state when sentinel off', async () => {
    mockGetSentinelEnabled.mockResolvedValue(false);
    renderSentinelBar();

    await waitFor(() => {
      expect(screen.getByText('已关闭')).toBeTruthy();
    });
    expect(mockGetRiskFindings).not.toHaveBeenCalled();
  });

  it('renders enabled state with no findings', async () => {
    mockGetSentinelEnabled.mockResolvedValue(true);
    mockGetRiskFindings.mockResolvedValue([]);
    renderSentinelBar();

    await waitFor(() => {
      expect(screen.getByText('全部清晰 ✓')).toBeTruthy();
    });
  });

  it('renders findings list with severity counts', async () => {
    mockGetSentinelEnabled.mockResolvedValue(true);
    mockGetRiskFindings.mockResolvedValue([
      makeFinding({ id: 'f1', severity: 'high' }),
      makeFinding({ id: 'f2', severity: 'high', risk_type: 'conflict' }),
      makeFinding({ id: 'f3', severity: 'medium', risk_type: 'near_due' }),
    ]);
    renderSentinelBar();

    await waitFor(() => {
      expect(screen.getByText(/发现 3 项风险/)).toBeTruthy();
    });
    expect(screen.getByText(/高 2/)).toBeTruthy();
    expect(screen.getByText(/中 1/)).toBeTruthy();
  });

  it('toggle enables sentinel and triggers scan', async () => {
    mockGetSentinelEnabled.mockResolvedValue(false);
    renderSentinelBar();

    await waitFor(() => {
      expect(screen.getByText('已关闭')).toBeTruthy();
    });

    // 点击开关开启
    const toggle = screen.getByTitle('开启哨兵（开始主动盯盘）');
    fireEvent.click(toggle);

    await waitFor(() => {
      expect(mockSetSentinelEnabled).toHaveBeenCalledWith(true);
    });
  });

  it('toggle disables sentinel and clears findings', async () => {
    mockGetSentinelEnabled.mockResolvedValue(true);
    mockGetRiskFindings.mockResolvedValue([makeFinding()]);
    renderSentinelBar();

    await waitFor(() => {
      expect(screen.getByText(/发现 1 项风险/)).toBeTruthy();
    });

    // 点击开关关闭
    const toggle = screen.getByTitle('关闭哨兵（停止后台扫描）');
    fireEvent.click(toggle);

    await waitFor(() => {
      expect(mockSetSentinelEnabled).toHaveBeenCalledWith(false);
    });
  });

  it('dismiss finding removes from list', async () => {
    mockGetSentinelEnabled.mockResolvedValue(true);
    mockGetRiskFindings.mockResolvedValue([
      makeFinding({ id: 'f1', title: '可忽略任务' }),
    ]);
    renderSentinelBar();

    await waitFor(() => {
      expect(screen.getByText('可忽略任务')).toBeTruthy();
    });

    // 点击 ✕ 忽略
    const dismissBtn = screen.getByTitle('忽略此提醒');
    fireEvent.click(dismissBtn);

    await waitFor(() => {
      expect(mockDismissFinding).toHaveBeenCalledWith('f1');
    });
  });

  it('rescan button calls rescanSentinel', async () => {
    mockGetSentinelEnabled.mockResolvedValue(true);
    mockGetRiskFindings.mockResolvedValue([]);
    renderSentinelBar();

    await waitFor(() => {
      expect(screen.getByText('全部清晰 ✓')).toBeTruthy();
    });

    const rescanBtn = screen.getByTitle('立即重新扫描');
    fireEvent.click(rescanBtn);

    await waitFor(() => {
      expect(mockRescanSentinel).toHaveBeenCalled();
    });
  });

  it('renders AI report and adopts suggestion', async () => {
    mockGetSentinelEnabled.mockResolvedValue(true);
    mockGetRiskFindings.mockResolvedValue([
      makeFinding({ id: 'f1', detail: '已超过截止日期' }),
    ]);
    mockGetSentinelReport.mockResolvedValue(null);

    // 捕获 sentinel-report 事件回调以模拟后端推送
    let reportCallback: ((event: { payload: SentinelReport }) => void) | null = null;
    mockListen.mockImplementation((event: string, cb: (event: unknown) => void) => {
      if (event === 'sentinel-report') {
        reportCallback = cb as (event: { payload: SentinelReport }) => void;
      }
      return Promise.resolve(() => {});
    });

    renderSentinelBar();

    await waitFor(() => {
      expect(screen.getByText('已超过截止日期')).toBeTruthy();
    });

    // 模拟后端推送 AI 综合研判报告
    expect(reportCallback).not.toBeNull();
    act(() => {
      reportCallback!({
        payload: {
          summary: '整体风险可控，优先处理逾期任务',
          briefs: [
            {
              finding_id: 'f1',
              root_cause: '排期失误导致逾期',
              priority: 'P1',
              suggestions: [
                { action_type: 'reschedule', target_task_id: 'ts1', label: '推迟到 2026-08-01', payload: '2026-08-01' },
              ],
            },
          ],
        },
      });
    });

    await waitFor(() => {
      expect(screen.getByText('整体风险可控，优先处理逾期任务')).toBeTruthy();
    });
    expect(screen.getByText(/排期失误导致逾期/)).toBeTruthy();
    expect(screen.getByText(/推迟到 2026-08-01/)).toBeTruthy();

    // 点击采纳建议
    const adoptBtn = screen.getByTitle('采纳：推迟到 2026-08-01');
    fireEvent.click(adoptBtn);
    await waitFor(() => {
      expect(mockApplySentinelSuggestion).toHaveBeenCalledWith('ts1', 'reschedule', '2026-08-01');
    });
  });
});
