// The base components every screen builds on.
import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { Button, IconButton } from "../ui/Button";
import { Chip } from "../ui/Chip";
import { EmptyState, NoticeBanner, ProgressIndicator } from "../ui/Feedback";
import { SidebarIcon } from "../ui/icons";
import { ListRow } from "../ui/ListRow";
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

    rerender(
      <Chip onClick={onClick} pressed>
        is:starred
      </Chip>,
    );
    expect(screen.getByRole("button").getAttribute("aria-pressed")).toBe(
      "true",
    );
  });

  it("SourceBadge names the source and abbreviates it", () => {
    render(
      <>
        <SourceBadge source="claudeCode" />
        <SourceBadge source="codex" />
        <SourceBadge source="gemini" />
      </>,
    );
    expect(screen.getByRole("img", { name: "Claude Code" }).textContent).toBe(
      "CC",
    );
    expect(screen.getByRole("img", { name: "Codex" }).textContent).toBe("CX");
    expect(screen.getByRole("img", { name: "gemini" }).textContent).toBe("GE");
  });

  it("ListRow shows its title, detail and metadata, and marks the selection", async () => {
    const onSelect = vi.fn();
    render(
      <ListRow
        title="Fix auth redirect loop"
        detail="…the login page keeps redirecting…"
        meta="2h"
        badge={<SourceBadge source="claudeCode" />}
        selected
        onSelect={onSelect}
      />,
    );
    const row = screen.getByRole("button", { name: /Fix auth redirect loop/ });
    expect(row.getAttribute("aria-current")).toBe("true");
    expect(screen.getByText("2h").className).toBe("meta");
    expect(screen.getByText("…the login page keeps redirecting…")).toBeTruthy();
    await userEvent.click(row);
    expect(onSelect).toHaveBeenCalledOnce();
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
});
