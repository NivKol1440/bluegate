export function normalizeSystemUsage(usage) {
  const percent = (value) => (
    typeof value === "number" && Number.isFinite(value)
      ? Math.max(0, Math.min(100, value))
      : null
  );
  const bytes = (value) => (
    Number.isSafeInteger(value) && value >= 0 ? value : null
  );
  const name = (value) => (
    typeof value === "string" && value.trim() ? value.trim() : null
  );

  return {
    cpuPercent: percent(usage?.cpuPercent),
    gpuPercent: percent(usage?.gpuPercent),
    npuPercent: percent(usage?.npuPercent),
    memoryPercent: percent(usage?.memoryPercent),
    memoryUsedBytes: bytes(usage?.memoryUsedBytes),
    memoryTotalBytes: bytes(usage?.memoryTotalBytes),
    cpuName: name(usage?.cpuName),
    gpuName: name(usage?.gpuName),
    npuName: name(usage?.npuName),
    memoryName: name(usage?.memoryName),
    deviceModel: name(usage?.deviceModel),
    operatingSystem: name(usage?.operatingSystem),
    architecture: name(usage?.architecture),
    gpuStatus: typeof usage?.gpuStatus === "string" ? usage.gpuStatus : "GPU data unavailable.",
    npuStatus: typeof usage?.npuStatus === "string" ? usage.npuStatus : "NPU data unavailable.",
  };
}

export function sparklinePoints(values) {
  const samples = values.filter((value) => typeof value === "number" && Number.isFinite(value));
  if (!samples.length) return "";
  const lastIndex = Math.max(1, samples.length - 1);
  return samples.map((value, index) => {
    const x = (index / lastIndex) * 100;
    const y = 24 - (Math.max(0, Math.min(100, value)) / 100) * 20;
    return `${x.toFixed(1)},${y.toFixed(1)}`;
  }).join(" ");
}
