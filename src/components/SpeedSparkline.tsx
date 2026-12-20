interface SpeedSparklineProps {
  samples: number[];
  height?: number;
}

export function SpeedSparkline({ samples, height = 42 }: SpeedSparklineProps) {
  const width = 280;
  if (samples.length < 2) {
    return (
      <div
        className="flex w-full items-center justify-center rounded border border-border bg-surface-muted text-[11px] text-fg-muted"
        style={{ height }}
      >
        Waiting for throughput samples...
      </div>
    );
  }

  const max = Math.max(...samples, 1);
  const points = samples
    .map((val, idx) => {
      const x = (idx / (samples.length - 1)) * width;
      const y = height - 4 - (val / max) * (height - 8);
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(" ");

  const areaPoints = `0,${height} ${points} ${width},${height}`;

  return (
    <svg
      viewBox={`0 0 ${width} ${height}`}
      preserveAspectRatio="none"
      className="w-full rounded border border-border bg-surface-muted"
      style={{ height }}
    >
      <polygon points={areaPoints} className="fill-accent/20" />
      <polyline
        points={points}
        fill="none"
        strokeWidth="2"
        className="stroke-accent"
        strokeLinejoin="round"
        strokeLinecap="round"
      />
    </svg>
  );
}
