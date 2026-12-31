import assert from "node:assert/strict";
import test from "node:test";
import { normalizeSystemUsage, sparklinePoints } from "../src/system-metrics-view.js";

test("system readings preserve unavailable GPU and NPU values instead of inventing zeros", () => {
  const usage = normalizeSystemUsage({
    cpuPercent: 36.5,
    gpuPercent: null,
    npuPercent: null,
    memoryPercent: 61,
  });

  assert.equal(usage.cpuPercent, 36.5);
  assert.equal(usage.gpuPercent, null);
  assert.equal(usage.npuPercent, null);
});

test("system readings clamp percentages and reject invalid memory totals", () => {
  const usage = normalizeSystemUsage({
    cpuPercent: 130,
    memoryPercent: -4,
    memoryUsedBytes: -1,
    memoryTotalBytes: Number.POSITIVE_INFINITY,
  });

  assert.equal(usage.cpuPercent, 100);
  assert.equal(usage.memoryPercent, 0);
  assert.equal(usage.memoryUsedBytes, null);
  assert.equal(usage.memoryTotalBytes, null);
});

test("system readings preserve detected hardware names and reject blank names", () => {
  const usage = normalizeSystemUsage({
    cpuName: "  Intel Core Ultra 7  ",
    gpuName: "Intel Arc Graphics",
    npuName: "",
    memoryName: "DDR5 · 5600 MT/s",
  });

  assert.equal(usage.cpuName, "Intel Core Ultra 7");
  assert.equal(usage.gpuName, "Intel Arc Graphics");
  assert.equal(usage.npuName, null);
  assert.equal(usage.memoryName, "DDR5 · 5600 MT/s");
});

test("system readings preserve the machine model, operating system, and architecture", () => {
  const usage = normalizeSystemUsage({
    deviceModel: "Lenovo ThinkPad",
    operatingSystem: "Windows 11 Pro",
    architecture: "x86_64",
  });

  assert.equal(usage.deviceModel, "Lenovo ThinkPad");
  assert.equal(usage.operatingSystem, "Windows 11 Pro");
  assert.equal(usage.architecture, "x86_64");
});

test("sparkline coordinates stay in range and remain empty without readings", () => {
  assert.equal(sparklinePoints([null, Number.NaN]), "");
  assert.equal(sparklinePoints([0, 100]), "0.0,24.0 100.0,4.0");
});
