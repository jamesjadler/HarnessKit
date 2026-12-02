import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { transport } from "@/lib/transport";
import { useEnvironmentStore } from "@/stores/environment-store";
import { DeviceConnections } from "../device-connections";
vi.mock("@/lib/transport", () => ({ transport: vi.fn() }));
const command = vi.fn();
const status = { address:"100.90.1.1", error:null, invitation:null, excluded:[], peers:[], candidates:[{id:"remote",name:"Other device",address:"100.90.1.2"}] };
beforeEach(() => {
  vi.resetAllMocks(); command.mockResolvedValue(undefined);
  useEnvironmentStore.setState({data:null,command});
  vi.mocked(transport).mockResolvedValue(status);
});
it("discovers without a click and pairs with the selected device code", async () => {
  render(<DeviceConnections />);
  await screen.findByRole("option",{name:/Other device/});
  expect(transport).toHaveBeenCalledWith("peer_command",{req:{action:"status"}});
  fireEvent.change(screen.getByLabelText("Device code"),{target:{value:"ABCD-EF01-2345"}});
  fireEvent.click(screen.getByRole("button",{name:"Pair devices"}));
  await waitFor(() => expect(transport).toHaveBeenCalledWith("peer_command",{req:{action:"pair",device:"remote",address:"100.90.1.2",code:"ABCD-EF01-2345"}}));
});
it("shows generated code and can cancel it", async () => {
  vi.mocked(transport).mockImplementation(async (_,args) => (args?.req as {action:string}).action === "generate" ? {...status,invitation:{code:"ABCD-EF01-2345",seconds:299}} : status);
  render(<DeviceConnections />);
  await waitFor(() => expect(screen.getByRole("button",{name:"Generate device code"})).toBeEnabled());
  fireEvent.click(screen.getByRole("button",{name:"Generate device code"}));
  expect(await screen.findByLabelText("This device’s pairing code")).toHaveTextContent("ABCD-EF01-2345");
  fireEvent.click(screen.getByRole("button",{name:"Cancel code"}));
  await waitFor(() => expect(transport).toHaveBeenCalledWith("peer_command",{req:{action:"cancel"}}));
});
it("requires confirmation before revocation and displays connection errors",async () => {
  vi.mocked(transport).mockResolvedValue({...status,peers:[{...status.candidates[0],error:"Device offline"}]});
  render(<DeviceConnections />);
  expect(await screen.findByText("Device offline")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button",{name:"Remove pairing with Other device"}));
  expect(screen.getByRole("alertdialog")).toBeInTheDocument();
  expect(transport).not.toHaveBeenCalledWith("peer_command",{req:{action:"revoke",device:"remote"}});
  fireEvent.click(screen.getByRole("button",{name:"Remove pairing"}));
  await waitFor(() => expect(transport).toHaveBeenCalledWith("peer_command",{req:{action:"revoke",device:"remote"}}));
});

it("shows discovery status instead of an empty dropdown", async () => {
  vi.mocked(transport).mockResolvedValue({...status,candidates:[]});
  render(<DeviceConnections />);
  expect(await screen.findByText(/No unpaired HarnessKit devices found/)).toBeInTheDocument();
  expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
});
it("shows a readable structured error", async () => {
  vi.mocked(transport).mockRejectedValue({kind:"Network",message:"Make sure to start Tailscale"});
  render(<DeviceConnections />);
  expect(await screen.findByRole("alert")).toHaveTextContent("Make sure to start Tailscale");
  expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
});
