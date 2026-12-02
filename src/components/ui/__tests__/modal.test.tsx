import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { Modal } from "../modal";
it("dismisses from the backdrop without triggering the underlying row", () => {
  const close = vi.fn(), row = vi.fn();
  render(<div onPointerDown={row}><Modal onClose={close} ariaLabel="Install on target"><button>Install</button></Modal></div>);
  fireEvent.pointerDown(screen.getByRole("dialog").parentElement!, {button:0});
  expect(close).toHaveBeenCalledOnce();
  expect(row).not.toHaveBeenCalled();
});
it("keeps inside interactions within the modal", () => {
  const close = vi.fn(), row = vi.fn();
  render(<div onClick={row}><Modal onClose={close}><button>Install</button></Modal></div>);
  fireEvent.pointerDown(screen.getByText("Install"), {button:0});
  fireEvent.click(screen.getByText("Install"));
  expect(close).not.toHaveBeenCalled();
  expect(row).not.toHaveBeenCalled();
});
it("protects an active installation from backdrop dismissal", () => {
  const close = vi.fn();
  render(<Modal onClose={close} busy><button>Installing</button></Modal>);
  fireEvent.pointerDown(screen.getByRole("dialog").parentElement!, {button:0});
  expect(close).not.toHaveBeenCalled();
});
