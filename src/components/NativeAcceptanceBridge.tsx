import { useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";

type AcceptanceTrayAction = "show" | "palette" | "quit";

interface NativeAcceptanceApi {
  tray(action: AcceptanceTrayAction): Promise<void>;
}

declare global {
  interface Window {
    __AGENT_HOTKEYS_ACCEPTANCE__?: NativeAcceptanceApi;
  }
}

export function NativeAcceptanceBridge() {
  useEffect(() => {
    if (import.meta.env.VITE_AGENT_HOTKEYS_ACCEPTANCE !== "1") return;

    const api: NativeAcceptanceApi = {
      tray: (action) => invoke<void>("acceptance_tray_action", { action }),
    };
    window.__AGENT_HOTKEYS_ACCEPTANCE__ = api;

    return () => {
      if (window.__AGENT_HOTKEYS_ACCEPTANCE__ === api) {
        delete window.__AGENT_HOTKEYS_ACCEPTANCE__;
      }
    };
  }, []);

  return null;
}
