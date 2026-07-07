interface ProgressBarProps {
  value: number; // 0–100
  height?: number;
  color?: string;
}

export default function ProgressBar({ value, height = 6, color }: ProgressBarProps) {
  return (
    <div
      className="progress-bar"
      role="progressbar"
      aria-valuenow={Math.min(100, Math.max(0, value))}
      aria-valuemin={0}
      aria-valuemax={100}
      style={{ height, borderRadius: height / 2 }}
    >
      <div
        className="progress-fill"
        style={{
          width: `${Math.min(100, Math.max(0, value))}%`,
          background: color || undefined,
        }}
      />
    </div>
  );
}
