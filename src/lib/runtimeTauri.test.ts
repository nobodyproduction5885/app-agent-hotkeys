import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));

vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

import { createTauriRuntimeApi } from "./runtimeTauri";

describe("Tauri runtime startup registration", () => {
  beforeEach(() => {
    invoke.mockReset();
  });

  it("delegates start-at-login changes to the verified Rust command", async () => {
    invoke.mockResolvedValueOnce(true);

    await expect(createTauriRuntimeApi().setStartAtLogin(true)).resolves.toBe(true);
    expect(invoke).toHaveBeenCalledWith("set_start_at_login", { enabled: true });
  });

  it("returns the Rust command's verified disabled state", async () => {
    invoke.mockResolvedValueOnce(false);

    await expect(createTauriRuntimeApi().setStartAtLogin(false)).resolves.toBe(false);
    expect(invoke).toHaveBeenCalledWith("set_start_at_login", { enabled: false });
  });
});
