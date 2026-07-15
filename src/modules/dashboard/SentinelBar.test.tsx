import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import SentinelBar from '@/modules/dashboard/SentinelBar';
import { NotifyProvider } from '@/hooks/useNotify';
import type { RiskFinding } from '@/types';

const mockGetRiskFindings = vi.fn();
const mockDismissFinding = vi.fn();
const mockRescanSentinel = vi.fn();
const mockGetSentinelEnabled = vi.fn();
const mockSetSentinelEnabled = vi.fn();
const mockListen = vi.fn();

vi.mock('@/services/tauri', () => ({
  getRiskFindings: () => mockGetRiskFindings(),
  dismissFinding: (...args: unknown[]) => mockDismissFinding(...args),
  rescanSentinel: (...args: unknown[]) => mockRescanSentinel(...args),
  getSentinelEnabled: () => mockGetSentinelEnabled(),
  setSentinelEnabled: (...args: unknown[]) => mockSetSentinelEnabled(...args),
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

  it('merges amplified findings by id', async () => {
    mockGetSentinelEnabled.mockResolvedValue(true);
    mockGetRiskFindings.mockResolvedValue([
      makeFinding({ id: 'f1', detail: '原始详情' }),
    ]);

    // 捕获 listen 回调以模拟事件推送
    let amplifiedCallback: ((event: { payload: RiskFinding[] }) => void) | null = null;
    mockListen.mockImplementation((event: string, cb: (event: { payload: RiskFinding[] }) => void) => {
      if (event === 'sentinel-findings-amplified') {
        amplifiedCallback = cb;
      }
      return Promise.resolve(() => {});
    });

    renderSentinelBar();

    await waitFor(() => {
      expect(screen.getByText('原始详情')).toBeTruthy();
    });

    // 模拟后端推送 amplified 事件
    expect(amplifiedCallback).not.toBeNull();
    amplifiedCallback!({
      payload: [makeFinding({ id: 'f1', detail: '原始详情\n💡 AI建议' })],
    });

    await waitFor(() => {
      expect(screen.getByText(/💡 AI建议/)).toBeTruthy();
    });
  });
});
