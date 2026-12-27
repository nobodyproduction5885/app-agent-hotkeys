import { describe, expect, it } from "vitest";
import { basename, formatDuration, isActiveStatus, normalizeSearch, statusLabel } from "./format";

describe("format helpers", () => {
  it("formats durations at useful precision", () => {
    expect(formatDuration(null)).toBe("—");
    expect(formatDuration(450)).toBe("450 ms");
    expect(formatDuration(1_250)).toBe("1.3 s");
    expect(formatDuration(65_000)).toBe("1m 5s");
  });

  it("normalizes paths and search", () => {
    expect(basename("C:\\Projects\\demo")).toBe("demo");
    expect(basename("/work/demo/")).toBe("demo");
    expect(normalizeSearch("  Build PROD  ")).toBe("build prod");
  });

  it("maps run statuses", () => {
    expect(statusLabel("service_running")).toBe("service running");
    expect(isActiveStatus("running")).toBe(true);
    expect(isActiveStatus("passed")).toBe(false);
  });
});
