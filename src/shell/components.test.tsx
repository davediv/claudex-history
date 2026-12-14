// The base components every screen builds on.
import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import claudeIcon from "../assets/sources/claude-icon.svg";
import codexIcon from "../assets/sources/codex-icon.svg";
import { Button, IconButton } from "../ui/Button";
import { Chip } from "../ui/Chip";
import {
  EmptyState,
  NoticeBanner,
  Problem,
  ProgressIndicator,
} from "../ui/Feedback";
import { SidebarIcon } from "../ui/icons";
import { SourceBadge } from "../ui/SourceBadge";

afterEach(cleanup);

describe("shell base components", () => {
  it("Button acts on click and never submits a form by default", async () => {
    const onClick = vi.fn();
    render(
      <Button variant="primary" onClick={onClick}>
        Rebuild
      </Button>,
    );
    const button = screen.getByRole("button", { name: "Rebuild" });
    expect(button.getAttribute("type")).toBe("button");
    expect(button.className).toContain("button--primary");
    await userEvent.click(button);
    expect(onClick).toHaveBeenCalledOnce();
  });

  it("Button stays focusable while busy, and ignores presses meanwhile", async () => {
    const onClick = vi.fn();
    const { rerender } = render(
      <Button busy onClick={onClick}>
        Checking…
      </Button>,
    );
    const button = screen.getByRole("button", { name: "Checking…" });
    button.focus();
    expect(button.getAttribute("aria-disabled")).toBe("true");
    expect((button as HTMLButtonElement).disabled).toBe(false);
    await userEvent.click(button);
    expect(onClick).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(button);

    rerender(<Button onClick={onClick}>Check now</Button>);
    expect(button.hasAttribute("aria-disabled")).toBe(false);
    await userEvent.click(button);
    expect(onClick).toHaveBeenCalledOnce();
  });

  it("IconButton is named by its label", () => {
    render(<IconButton label="Hide sidebar" icon={<SidebarIcon />} />);
    const button = screen.getByRole("button", { name: "Hide sidebar" });
    expect(button.getAttribute("title")).toBe("Hide sidebar");
  });

  it("Chip is plain text without an action and a toggle with one", async () => {
    const onClick = vi.fn();
    const { rerender } = render(<Chip>Read middleware.ts</Chip>);
    expect(screen.queryByRole("button")).toBeNull();
    expect(screen.getByText("Read middleware.ts")).toBeTruthy();

    rerender(<Chip label="Edited 3 files">+3</Chip>);
    expect(screen.getByText("Edited 3 files").className).toBe(
      "visually-hidden",
    );
    expect(screen.getByText("+3").closest("[aria-hidden]")).toBeTruthy();

    rerender(
      <Chip onClick={onClick} expanded={false}>
        Edit middleware.ts
      </Chip>,
    );
    const chip = screen.getByRole("button", { name: "Edit middleware.ts" });
    expect(chip.getAttribute("aria-expanded")).toBe("false");
    await userEvent.click(chip);
    expect(onClick).toHaveBeenCalledOnce();
  });

  it("SourceBadge shows a known source's icon and abbreviates one not known", () => {
    render(
      <>
        <SourceBadge source="claudeCode" />
        <SourceBadge source="codex" />
        <SourceBadge source="gemini" />
      </>,
    );
    const claude = screen.getByRole("img", { name: "Claude Code" });
    const codex = screen.getByRole("img", { name: "Codex" });
    expect(claude.getAttribute("src")).toBe(claudeIcon);
    expect(codex.getAttribute("src")).toBe(codexIcon);
    expect(claude.textContent).toBe("");
    expect(screen.getByRole("img", { name: "gemini" }).textContent).toBe("GE");
  });

  it("SourceBadge can be only seen, where its row already names the source", () => {
    const { container } = render(<SourceBadge source="codex" hidden />);
    expect(screen.queryByRole("img")).toBeNull();
    expect(container.querySelector("img")?.getAttribute("title")).toBe("Codex");
  });

  it("EmptyState shows its title, description and action", () => {
    render(
      <EmptyState
        title="No sessions yet"
        description="Sessions appear once indexed."
        action={<Button>Add a folder</Button>}
      />,
    );
    expect(screen.getByText("No sessions yet")).toBeTruthy();
    expect(screen.getByText("Sessions appear once indexed.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Add a folder" })).toBeTruthy();
  });

  it("ProgressIndicator reports a known fraction and leaves an unknown one open", () => {
    const { rerender } = render(
      <ProgressIndicator label="Indexing" value={0.426} />,
    );
    const bar = screen.getByRole("progressbar", { name: "Indexing" });
    expect(bar.getAttribute("aria-valuenow")).toBe("43");

    rerender(<ProgressIndicator label="Indexing" />);
    expect(screen.getByRole("progressbar").hasAttribute("aria-valuenow")).toBe(
      false,
    );
  });

  it("NoticeBanner announces errors at once and can be dismissed", async () => {
    const onDismiss = vi.fn();
    const { rerender } = render(
      <NoticeBanner
        tone="error"
        title="Codex store missing"
        onDismiss={onDismiss}
      >
        The folder was moved.
      </NoticeBanner>,
    );
    expect(screen.getByRole("alert").textContent).toContain(
      "The folder was moved.",
    );
    await userEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(onDismiss).toHaveBeenCalledOnce();

    rerender(<NoticeBanner>Indexing paused.</NoticeBanner>);
    expect(screen.getByRole("status").textContent).toBe("Indexing paused.");
  });

  it("Problem says why something failed, under its title, and nothing otherwise", () => {
    const { rerender } = render(
      <Problem title="The index could not be rebuilt" problem={null} />,
    );
    expect(screen.queryByRole("alert")).toBeNull();

    rerender(
      <Problem
        title="The index could not be rebuilt"
        problem="The library is locked."
      />,
    );
    const alert = screen.getByRole("alert");
    expect(alert.textContent).toContain("The index could not be rebuilt");
    expect(alert.textContent).toContain("The library is locked.");
  });
});
