import type { RuntimeApi } from "../types";
import { createMockRuntimeApi } from "./runtimeMock";
import { createTauriRuntimeApi } from "./runtimeTauri";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__);
}

let runtimeApi: RuntimeApi | null = null;

export function getRuntimeApi(): RuntimeApi {
  if (!runtimeApi) {
    runtimeApi = isTauriRuntime() ? createTauriRuntimeApi() : createMockRuntimeApi();
  }
  return runtimeApi;
}
