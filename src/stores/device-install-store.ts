import { create } from "zustand";
import { transport } from "@/lib/transport";
import { parseError } from "@/lib/error-types";
export interface DeviceDeployment {
  id: string;
  extension_id: string;
  environment: string;
  agent: string;
  keep_synced: boolean;
  accepted?: string | null;
  status: string;
  error: string | null;
}
export interface InstallPreview {
  supported: boolean;
  reason?: string;
  warnings: string[];
  requires_command_override: boolean;
}
interface State {
  deployments: DeviceDeployment[];
  loading: boolean;
  loaded: boolean;
  error: string | null;
  refresh: () => Promise<void>;
  command: (req: Record<string, unknown>) => Promise<void>;
}
export const useDeviceInstallStore = create<State>((set, get) => ({
  deployments: [], loading: false, loaded: false, error: null,
  async refresh() {
    if (get().loading) return;
    set({loading:true});
    try {
      const result = await transport<{deployments: DeviceDeployment[]}>("extension_device_install", {req:{action:"list"}});
      set({deployments:result.deployments, loaded:true, error:null});
    } catch (e) { set({error:parseError(e).message}); }
    finally { set({loading:false}); }
  },
  async command(req) {
    const result = await transport<{deployments: DeviceDeployment[]}>("extension_device_install", {req});
    set({deployments:result.deployments, loaded:true, error:null});
  },
}));
