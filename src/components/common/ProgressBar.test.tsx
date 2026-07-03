import { describe, it, expect } from 'vitest';
import { render, screen } from '@testing-library/react';
import ProgressBar from '@/components/common/ProgressBar';

describe('ProgressBar', () => {
  it('should render with correct width', () => {
    render(<ProgressBar value={65} />);

    const fill = document.querySelector('.progress-fill') as HTMLElement;
    expect(fill).toBeTruthy();
    expect(fill.style.width).toBe('65%');
  });

  it('should clamp values above 100', () => {
    render(<ProgressBar value={150} />);

    const fill = document.querySelector('.progress-fill') as HTMLElement;
    expect(fill.style.width).toBe('100%');
  });

  it('should clamp values below 0', () => {
    render(<ProgressBar value={-10} />);

    const fill = document.querySelector('.progress-fill') as HTMLElement;
    expect(fill.style.width).toBe('0%');
  });

  it('should render with custom height', () => {
    render(<ProgressBar value={50} height={10} />);

    const bar = document.querySelector('.progress-bar') as HTMLElement;
    expect(bar.style.height).toBe('10px');
  });
});
