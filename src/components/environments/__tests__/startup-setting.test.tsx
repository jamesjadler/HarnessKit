import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { isDesktop, transport } from "@/lib/transport";
import { StartupSetting } from "../startup-setting";
vi.mock("@/lib/transport", () => ({ isDesktop: vi.fn(), transport: vi.fn() }));
beforeEach(() => { vi.resetAllMocks(); vi.mocked(isDesktop).mockReturnValue(true); });
it("reads OS state and enables and disables startup", async () => {
  vi.mocked(transport).mockResolvedValueOnce(false).mockResolvedValueOnce(true).mockResolvedValueOnce(false);
  render(<StartupSetting />);
  const toggle = screen.getByRole("checkbox", { name: "Launch on startup" });
  await waitFor(() => expect(toggle).toBeEnabled());
  fireEvent.click(toggle);
  await waitFor(() => expect(toggle).toBeChecked());
  expect(transport).toHaveBeenCalledWith("startup_setting", {enabled: true});
  fireEvent.click(toggle);
  await waitFor(() => expect(toggle).not.toBeChecked());
  expect(transport).toHaveBeenCalledWith("startup_setting", {enabled: false});
});
it("retains the confirmed state on failure and displays the message", async () => {
  vi.mocked(transport).mockResolvedValueOnce(false).mockRejectedValueOnce({kind:"Internal",message:"Could not register startup"});
  render(<StartupSetting />);
  const toggle = screen.getByRole("checkbox");
  await waitFor(() => expect(toggle).toBeEnabled());
  fireEvent.click(toggle);
  expect(await screen.findByRole("alert")).toHaveTextContent("Could not register startup");
  expect(toggle).not.toBeChecked();
});
it("does not offer OS startup in the browser", () => {
  vi.mocked(isDesktop).mockReturnValue(false);
  render(<StartupSetting />);
  expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
  expect(transport).not.toHaveBeenCalled();
});
