import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { DeviceInstallTargets } from "../device-install-targets";
import { useEnvironmentStore } from "@/stores/environment-store";
import { useDeviceInstallStore } from "@/stores/device-install-store";
import { transport } from "@/lib/transport";
import type { GroupedExtension } from "@/lib/types";
import type { EnvironmentOverview } from "@/lib/environments";
vi.mock("@/lib/transport", () => ({ transport: vi.fn() }));
const group = {name:"example",kind:"mcp",instances:[{id:"source",environment_id:"local"}]} as GroupedExtension;
const command = vi.fn();
beforeEach(() => {
  vi.resetAllMocks();command.mockResolvedValue(undefined);
  useDeviceInstallStore.setState({agentJobs:[],deployments:[],loaded:true,loading:false,error:null,refresh:vi.fn(),command});
  useEnvironmentStore.setState({data:{registry:{environments:[{id:"local",machine:"Desktop",name:"Windows",os:"windows"},{id:"remote",machine:"Laptop",name:"macOS",os:"macos",connection:{type:"peer"}}],catalog:[{environment:"remote",name:"codex",enabled:true,detected:true,home_enabled:true}]}} as EnvironmentOverview});
  vi.mocked(transport).mockResolvedValue({supported:true,warnings:[],requires_command_override:false});
});
it("prompts from an absent environment icon and defaults to synchronized installation", async () => {
  render(<DeviceInstallTargets group={group} />);
  const target = screen.getByRole("button",{name:/Laptop.*Not installed/});
  fireEvent.click(target);
  expect(screen.getByRole("checkbox",{name:"Keep synchronized"})).toBeChecked();
  await waitFor(() => expect(screen.getByRole("button",{name:"Install on target"})).toBeEnabled());
  expect(command).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button",{name:"Install on target"}));
  await waitFor(() => expect(command).toHaveBeenCalledWith(expect.objectContaining({action:"install",extension_id:"source",environment:"remote",agent:"codex",keep_synced:true})));
});
it("blocks unsupported installs and displays the backend reason", async () => {
  vi.mocked(transport).mockResolvedValue({supported:false,reason:"This plugin has no portable installer",warnings:[],requires_command_override:false});
  render(<DeviceInstallTargets group={{...group,kind:"plugin"}} />);
  fireEvent.click(screen.getByRole("button",{name:/Laptop.*Not installed/}));
  expect(await screen.findByText("This plugin has no portable installer")).toBeInTheDocument();
  expect(screen.getByRole("button",{name:"Install on target"})).toBeDisabled();
});
it("allows opting out after install without removing the copy", async () => {
  useDeviceInstallStore.setState({deployments:[{id:"copy",extension_id:"source",environment:"remote",agent:"codex",keep_synced:true,accepted:"fingerprint",status:"installed",error:null}]});
  render(<DeviceInstallTargets group={group} />);
  fireEvent.click(screen.getByRole("button",{name:/Laptop.*Installed/}));
  fireEvent.click(screen.getByRole("checkbox",{name:"Keep synchronized"}));
  await waitFor(() => expect(command).toHaveBeenCalledWith({action:"set_sync",id:"copy",keep_synced:false}));
});
it("defaults to the installed agent instead of catalog order", async () => {
  const data = useEnvironmentStore.getState().data!;
  data.registry.catalog!.unshift({...data.registry.catalog![0], name:"claude"});
  render(<DeviceInstallTargets group={{...group,agents:["codex"]}} />);
  fireEvent.click(screen.getByRole("button",{name:/Laptop.*Not installed/}));
  expect(screen.getByRole("combobox",{name:"Target agent"})).toHaveValue("codex");
});
it("defaults multiple installed agents to All and installs each target", async () => {
  const data = useEnvironmentStore.getState().data!;
  data.registry.catalog!.push({...data.registry.catalog![0], name:"claude"});
  render(<DeviceInstallTargets group={{...group,agents:["codex","claude"]}} />);
  fireEvent.click(screen.getByRole("button",{name:/Laptop.*Not installed/}));
  expect(screen.getByRole("combobox",{name:"Target agent"})).toHaveValue("all");
  await waitFor(() => expect(screen.getByRole("button",{name:"Install on target"})).toBeEnabled());
  fireEvent.click(screen.getByRole("button",{name:"Install on target"}));
  await waitFor(() => expect(command).toHaveBeenCalledTimes(2));
  expect(command).toHaveBeenCalledWith(expect.objectContaining({agent:"claude"}));
  expect(command).toHaveBeenCalledWith(expect.objectContaining({agent:"codex"}));
});

it("queues independently of direct install support and keeps installer separate from targets", async () => {
  const data = useEnvironmentStore.getState().data!;
  data.registry.catalog!.push({...data.registry.catalog![0], name:"claude"});
  vi.mocked(transport).mockResolvedValue({supported:false,reason:"Launcher missing",warnings:[],requires_command_override:false});
  render(<DeviceInstallTargets group={{...group,agents:["codex","claude"]}} />);
  fireEvent.click(screen.getByRole("button",{name:/Laptop.*Not installed/}));
  fireEvent.change(screen.getByRole("combobox",{name:"Agent performing installation"}),{target:{value:"claude"}});
  fireEvent.click(screen.getByRole("button",{name:"Queue install for next agent session"}));
  await waitFor(() => expect(command).toHaveBeenCalledWith({action:"queue",extension_id:"source",environment:"remote",installer:"claude",agents:["codex","claude"]}));
});

it("shows client instructions and hides direct-install warnings for a queued request", async () => {
  useDeviceInstallStore.setState({agentJobs:[{id:"queued",extension_id:"source",environment:"remote",installer:"codex",agents:["codex"],status:"queued",outcome:null}]});
  render(<DeviceInstallTargets group={group} />);
  fireEvent.click(screen.getByRole("button",{name:/Laptop.*Not installed/}));
  expect(screen.getByText("Installation queued on Laptop.")).toBeInTheDocument();
  expect(screen.getByText(/open a new codex session/)).toBeInTheDocument();
  expect(screen.queryByRole("button",{name:"Install on target"})).not.toBeInTheDocument();
  expect(screen.queryByRole("checkbox",{name:"Keep synchronized"})).not.toBeInTheDocument();
  expect(transport).not.toHaveBeenCalled();
});

it.each(["configured", "attempted", "failed", "complete"])("keeps direct-install warnings hidden after agent request becomes %s", status => {
  useDeviceInstallStore.setState({agentJobs:[{id:"request",extension_id:"source",environment:"remote",installer:"codex",agents:["codex"],status,outcome:"Request outcome"}]});
  render(<DeviceInstallTargets group={group} />);
  fireEvent.click(screen.getByRole("button",{name:/Laptop.*Not installed/}));
  expect(screen.getByText("Request outcome")).toBeInTheDocument();
  expect(screen.queryByRole("button",{name:"Install on target"})).not.toBeInTheDocument();
  expect(screen.queryByRole("checkbox",{name:"Keep synchronized"})).not.toBeInTheDocument();
  expect(transport).not.toHaveBeenCalled();
});
