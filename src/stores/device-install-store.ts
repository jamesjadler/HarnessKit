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
export interface AgentInstallJob {
  id: string; extension_id: string; environment: string | null; installer: string;
  agents: string[]; status: string; outcome: string | null;
}
export interface ExtensionPresence {
  environment: string;
  entries: {name:string; kind:string; agent:string; enabled:boolean}[];
  error: string | null;
}
interface State {
  presence: ExtensionPresence[];
  agentJobs: AgentInstallJob[];
  deployments: DeviceDeployment[];
  loading: boolean;
  loaded: boolean;
  error: string | null;
  refresh: () => Promise<void>;
  command: (req: Record<string, unknown>) => Promise<void>;
}
export const useDeviceInstallStore = create<State>((set, get) => ({
  presence: [], agentJobs: [], deployments: [], loading: false, loaded: false, error: null,
  async refresh() {
    if (get().loading) return;
    set({loading:true});
    try {
      const result = await transport<{deployments: DeviceDeployment[]; agent_jobs?: AgentInstallJob[]; presence?: ExtensionPresence[]}>("extension_device_install", {req:{action:"queue_list"}});
      set({deployments:result.deployments, ...(result.presence ? {presence:result.presence} : {}), ...(result.agent_jobs ? {agentJobs:result.agent_jobs} : {}), loaded:true, error:null});
    } catch (e) { set({error:parseError(e).message}); }
    finally { set({loading:false}); }
  },
  async command(req) {
    const result = await transport<{deployments: DeviceDeployment[]; agent_jobs?: AgentInstallJob[]; presence?: ExtensionPresence[]}>("extension_device_install", {req});
    set({deployments:result.deployments, ...(result.presence ? {presence:result.presence} : {}), ...(result.agent_jobs ? {agentJobs:result.agent_jobs} : {}), loaded:true, error:null});
  },
}));

// One refresh timer shared by all visible extension rows.
let pollingUsers = 0;
let pollingTimer: ReturnType<typeof setInterval> | undefined;
export function subscribeDeviceInstallPolling() {
  if (++pollingUsers === 1) {
    pollingTimer = setInterval(() => { void useDeviceInstallStore.getState().refresh(); }, 15000);
  }
  return () => {
    if (--pollingUsers === 0 && pollingTimer !== undefined) {
      clearInterval(pollingTimer);
      pollingTimer = undefined;
    }
  };
}
