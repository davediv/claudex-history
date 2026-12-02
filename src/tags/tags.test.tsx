// Stars and tags (FEAT-P4-006, US-33, US-34, D-84).
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { BackendContext } from "../bridge";
import { createMockBackend } from "../bridge/mock";
import { QuickSearch } from "../panel/QuickSearch";
import {
  option,
  renderShell,
  sidebar,
  stubTranscriptLayout,
  untilListed,
} from "../test/shell";

const MAIN_TITLE = "Fix search ranking";
const CODEX_TITLE = "Tune search ranking";

function titles(): string[] {
  return screen
    .queryAllByRole("option")
    .map((row) => row.querySelector(".list-row__title")?.textContent ?? "");
}

async function open(user: ReturnType<typeof userEvent.setup>, title: string) {
  await user.click(await untilListed(title));
  await screen.findByRole("heading", { level: 2, name: title });
  return within(screen.getByRole("region", { name: "Transcript" }));
}

async function tag(
  user: ReturnType<typeof userEvent.setup>,
  transcript: ReturnType<typeof within>,
  name: string,
) {
  await user.type(
    transcript.getByRole("combobox", { name: "Add a tag" }),
    `${name}{Enter}`,
  );
  await transcript.findByRole("button", { name: `Remove tag ${name}` });
}

beforeEach(() => {
  localStorage.clear();
  stubTranscriptLayout();
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("starring a session", () => {
  it("stars and unstars from the transcript header, and Starred lists it", async () => {
    const user = userEvent.setup();
    renderShell();
    const transcript = await open(user, MAIN_TITLE);
    const star = transcript.getByRole("button", { name: "Star" });
    expect(star.getAttribute("aria-pressed")).toBe("false");
    await user.click(star);
    await waitFor(() => expect(star.getAttribute("aria-pressed")).toBe("true"));

    const starred = sidebar().getByRole("button", { name: /^Starred/ });
    await waitFor(() => expect(starred.textContent).toContain("1"));
    await user.click(starred);
    await waitFor(() => expect(titles()).toEqual([MAIN_TITLE]));
    expect(
      within(option(MAIN_TITLE)!).getByRole("img", {
        name: "Starred",
        hidden: true,
      }),
    ).toBeTruthy();

    await user.click(star);
    await waitFor(() => expect(titles()).toEqual([]));
    await waitFor(() => expect(starred.textContent).toContain("0"));
  });

  it("stars and unstars from a list row's menu", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    const setStarred = vi.spyOn(backend, "setStarred");
    renderShell(backend);
    fireEvent.contextMenu(await untilListed(CODEX_TITLE), {
      clientX: 40,
      clientY: 80,
    });
    await user.click(screen.getByRole("menuitem", { name: "Star" }));
    expect(setStarred).toHaveBeenCalledWith(
      "codex",
      "c0de0000-0000-7000-8000-000000000001",
      true,
    );
    await waitFor(() =>
      expect(
        within(option(CODEX_TITLE)!).queryByRole("img", {
          name: "Starred",
          hidden: true,
        }),
      ).toBeTruthy(),
    );
    fireEvent.contextMenu(option(CODEX_TITLE)!, { clientX: 40, clientY: 80 });
    await user.click(screen.getByRole("menuitem", { name: "Unstar" }));
    await waitFor(() =>
      expect(
        within(option(CODEX_TITLE)!).queryByRole("img", {
          name: "Starred",
          hidden: true,
        }),
      ).toBeNull(),
    );
  });

  it("shows a star given from a row's menu in the open transcript's header", async () => {
    const user = userEvent.setup();
    renderShell();
    const transcript = await open(user, MAIN_TITLE);
    const star = transcript.getByRole("button", { name: "Star" });
    expect(star.getAttribute("aria-pressed")).toBe("false");
    fireEvent.contextMenu(option(MAIN_TITLE)!, { clientX: 40, clientY: 80 });
    await user.click(screen.getByRole("menuitem", { name: "Star" }));
    await waitFor(() =>
      expect(
        transcript
          .getByRole("button", { name: "Star" })
          .getAttribute("aria-pressed"),
      ).toBe("true"),
    );
  });
});

describe("tagging sessions", () => {
  it("tags two sessions alike, lists the tag with its count, and drops it once unused", async () => {
    const user = userEvent.setup();
    renderShell();
    let transcript = await open(user, MAIN_TITLE);
    await tag(user, transcript, "keep");
    await tag(user, transcript, "ranking");

    // The second session takes its tag from a row's menu, suggested.
    fireEvent.contextMenu(await untilListed(CODEX_TITLE), {
      clientX: 40,
      clientY: 80,
    });
    await user.click(screen.getByRole("menuitem", { name: "Tags…" }));
    const dialog = within(
      screen.getByRole("dialog", { name: `Tags for “${CODEX_TITLE}”` }),
    );
    const field = dialog.getByRole("combobox", { name: "Add a tag" });
    // The field's own suggestions: the tags already in use.
    const suggestions = () =>
      [
        ...(document.getElementById(field.getAttribute("list") ?? "")
          ?.children ?? []),
      ].map((entry) => (entry as HTMLOptionElement).value);
    await waitFor(() => expect(suggestions()).toEqual(["keep", "ranking"]));
    await user.type(field, "KEEP{Enter}");
    await dialog.findByRole("button", { name: "Remove tag KEEP" });
    await user.click(dialog.getByRole("button", { name: "Done" }));

    const keep = await sidebar().findByRole("button", { name: /^#keep/ });
    await waitFor(() => expect(keep.textContent).toContain("2"));
    await user.click(keep);
    await waitFor(() =>
      expect(titles().sort()).toEqual([MAIN_TITLE, CODEX_TITLE].sort()),
    );
    expect(option(MAIN_TITLE)!.textContent).toContain("#keep");

    // A tag no session holds any longer leaves the sidebar.
    transcript = await open(user, MAIN_TITLE);
    await user.click(
      transcript.getByRole("button", { name: "Remove tag ranking" }),
    );
    await waitFor(() =>
      expect(sidebar().queryByRole("button", { name: /^#ranking/ })).toBeNull(),
    );
  });

  it("says why a tag cannot be added", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    backend.fail("addTag", "The library is busy.");
    renderShell(backend);
    const transcript = await open(user, MAIN_TITLE);
    await user.type(
      transcript.getByRole("combobox", { name: "Add a tag" }),
      "keep{Enter}",
    );
    expect((await transcript.findByRole("alert")).textContent).toBe(
      "The library is busy.",
    );
  });
});

describe("searching by star and tag", () => {
  it("turns is:starred and tag: into chips in the main search", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    await backend.setStarred(
      "claudeCode",
      "c1a0de00-0000-4000-8000-000000000001",
      true,
    );
    await backend.addTag(
      "codex",
      "c0de0000-0000-7000-8000-000000000001",
      "keep",
    );
    renderShell(backend);
    await untilListed(MAIN_TITLE);
    const search = screen.getByRole("searchbox", { name: "Search" });
    await user.click(search);
    await user.keyboard("is:starred ");
    await waitFor(() => expect(titles()).toEqual([MAIN_TITLE]));
    await user.keyboard("{Backspace}tag:keep ");
    await waitFor(() => expect(titles()).toEqual([CODEX_TITLE]));
    expect(
      screen.getAllByRole("button", { name: /tag:keep/ }).length,
    ).toBeGreaterThan(0);
  });

  it("turns them into chips in the quick-search panel too", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    await backend.addTag(
      "codex",
      "c0de0000-0000-7000-8000-000000000001",
      "keep",
    );
    render(
      <BackendContext value={backend}>
        <QuickSearch />
      </BackendContext>,
    );
    await user.type(
      screen.getByRole("searchbox", { name: "Search" }),
      "tag:keep ranking",
    );
    const results = await screen.findByRole("listbox", {
      name: "Quick search results",
    });
    await waitFor(() =>
      expect(within(results).getAllByRole("option")).toHaveLength(1),
    );
    expect(within(results).getByRole("option").textContent).toContain(
      CODEX_TITLE,
    );
  });
});
