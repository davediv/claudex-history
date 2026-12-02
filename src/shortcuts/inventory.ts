// Every action in the PRD's §3, and how it is done without a pointer
// (NFR-12, D-88), kept beside the tests that check it (shortcuts.test.tsx):
// each shortcut named is one the registry binds, and every story of §3 is
// here, either with its actions or as one that asks nothing of the person.
//
// "Tab to X" means X is a control in the tab order; Enter or Space presses
// it (the `press` shortcut).

import type { ShortcutId } from "./registry";

export type KeyboardAction = {
  /** The user story it serves. */
  story: string;
  /** What the person does. */
  action: string;
  /** How, by keyboard alone. */
  how: string;
  /** The registry's shortcuts it uses. */
  shortcuts: readonly ShortcutId[];
};

export const KEYBOARD_ACTIONS: readonly KeyboardAction[] = [
  // 3.2 Library.
  {
    story: "US-06",
    action: "Browse every session, newest first, and open one",
    how: "Tab to the list of sessions; Up and Down open the next or previous; Page Up, Page Down, Home and End move further",
    shortcuts: ["nextControl", "listMove", "listPage", "listEnds"],
  },
  {
    story: "US-07",
    action: "List the sessions machines started, or every session",
    how: "Tab to the list's Show choice; Left and Right change it",
    shortcuts: ["nextControl", "choose"],
  },
  {
    story: "US-08",
    action: "Go to Everything, Starred, a project or a tag in the sidebar",
    how: "Tab to the sidebar's item and press it; Control-Command-S shows or hides the sidebar",
    shortcuts: ["nextControl", "press", "toggleSidebar"],
  },
  {
    story: "US-08",
    action: "Resize the sidebar or the list",
    how: "Tab to a pane's divider; Left and Right narrow or widen it",
    shortcuts: ["nextControl", "resizePane"],
  },

  // 3.3 Transcript.
  {
    story: "US-09",
    action: "Read a session as a conversation",
    how: "Open it from the list; Tab into its messages, which scroll by key",
    shortcuts: ["listMove", "nextControl"],
  },
  {
    story: "US-09",
    action: "Show or hide the context around the conversation",
    how: "Tab to the transcript's Show context switch and press it",
    shortcuts: ["nextControl", "press"],
  },
  {
    story: "US-10",
    action: "See what a tool call did",
    how: "Tab to the call's chip and press it, or to Expand all",
    shortcuts: ["nextControl", "press"],
  },
  {
    story: "US-11",
    action: "Open a subagent's transcript from the call that spawned it",
    how: "Tab to the subagent's chip and press it",
    shortcuts: ["nextControl", "press"],
  },
  {
    story: "US-13",
    action: "Find text in the open transcript",
    how: "Command-F; Return and Shift-Return step through the matches; Esc closes it",
    shortcuts: ["find", "findNext", "findPrevious", "findClose"],
  },

  // 3.4 Search.
  {
    story: "US-14",
    action: "Search every session",
    how: "Command-K, then type",
    shortcuts: ["focusSearch"],
  },
  {
    story: "US-15",
    action: "Open a hit on its message",
    how: "Up and Down in the search field choose the hit; Return opens it; Esc clears the search",
    shortcuts: ["searchMove", "searchOpen", "searchClear"],
  },
  {
    story: "US-16",
    action: "Search tool output and thinking too, or order by newest",
    how: "Tab to the results' switch or order choice; Space or Left and Right change it",
    shortcuts: ["nextControl", "press", "choose"],
  },
  {
    story: "US-17",
    action:
      "Narrow a search by source, project, date, branch, model, tag or star",
    how: "Type an operator such as project:, and take a suggestion with Tab or Return; Delete at the start of the field takes the last filter off; or Tab to the filter menu",
    shortcuts: [
      "searchMove",
      "searchTake",
      "searchOpen",
      "searchChipOff",
      "menuMove",
    ],
  },

  // 3.5 Quick-search panel and menu bar.
  {
    story: "US-18",
    action: "Search from whatever app is in front",
    how: "The quick-search hotkey (Option-Shift-Space unless changed in Settings), then type",
    shortcuts: [],
  },
  {
    story: "US-19",
    action: "Open, resume or copy a hit from the panel",
    how: "Up and Down choose the hit; Return opens it in the main window, Command-Return resumes it, Command-C copies its message; Esc hides the panel",
    shortcuts: [
      "panelMove",
      "panelOpen",
      "panelResume",
      "panelCopy",
      "panelHide",
    ],
  },

  // 3.6 Archive.
  {
    story: "US-22",
    action: "Add or remove a folder of sessions",
    how: "Command-comma, Tab to Add folder… or a folder's Remove, and press it",
    shortcuts: ["settings", "nextControl", "press"],
  },
  {
    story: "US-23",
    action: "Turn the archive off, or purge it",
    how: "In Settings, Tab to the archive's switch or Purge archive…, press it, and answer the question",
    shortcuts: ["settings", "nextControl", "press", "close"],
  },
  {
    story: "US-24",
    action: "Read how long the vendor keeps sessions, and copy its setting",
    how: "In Settings, Tab to Copy setting name and press it",
    shortcuts: ["settings", "nextControl", "press"],
  },

  // 3.7 Projects.
  {
    story: "US-26",
    action: "See a repository's sessions from both sources in order",
    how: "Tab to the project in the sidebar and press it; Tab through its timeline and press a session to open it",
    shortcuts: ["nextControl", "press"],
  },

  // 3.8 Resume.
  {
    story: "US-27",
    action: "Resume a session in the terminal",
    how: "Command-Return on the selected session, or Tab to the transcript's Resume",
    shortcuts: ["resume", "nextControl", "press"],
  },
  {
    story: "US-28",
    action: "Open the session in the vendor's desktop app",
    how: "The session's menu (Shift-F10 or the menu key), or the menu beside Resume; Up and Down, then Return",
    shortcuts: ["menu", "menuMove", "press"],
  },
  {
    story: "US-29",
    action: "Copy the resume command",
    how: "The session's menu, or the menu beside Resume: Copy resume command",
    shortcuts: ["menu", "menuMove", "press"],
  },

  // 3.9 Copy and export.
  {
    story: "US-30",
    action: "Copy one message as Markdown",
    how: "Tab to the message's Copy message as Markdown button and press it",
    shortcuts: ["nextControl", "press"],
  },
  {
    story: "US-31",
    action: "Export a session as Markdown, to the clipboard or a file",
    how: "Tab to the transcript's Export…, press it, choose in the dialog; Esc closes it",
    shortcuts: ["nextControl", "press", "close"],
  },

  // 3.10 Stars and tags.
  {
    story: "US-33",
    action: "Star or unstar a session",
    how: "The session's menu: Star; or Tab to the transcript's Star",
    shortcuts: ["menu", "menuMove", "nextControl", "press"],
  },
  {
    story: "US-34",
    action: "Add or take off a tag",
    how: "The session's menu: Tags…; or Tab to the transcript's tag field, type, and Return; a tag's remove button takes it off",
    shortcuts: ["menu", "menuMove", "nextControl", "press", "close"],
  },

  // 3.11 Stats.
  {
    story: "US-35",
    action: "See what was spent over time",
    how: "Tab to Stats in the sidebar and press it; Left and Right change the period",
    shortcuts: ["nextControl", "press", "choose"],
  },
  {
    story: "US-36",
    action: "See which repositories took the most",
    how: "On Stats, the table of repositories ranks them over the period chosen with Left and Right",
    shortcuts: ["nextControl", "choose"],
  },
  {
    story: "US-37",
    action: "See when the work was done",
    how: "On Stats, Tab to the activity chart; the arrows move through its days",
    shortcuts: ["nextControl", "chartMove"],
  },

  // 3.12 Privacy controls.
  {
    story: "US-38",
    action: "Remove a session from the app",
    how: "Delete on the selected session, its menu, or the transcript's Remove…; then confirm",
    shortcuts: ["remove", "menu", "nextControl", "press", "close"],
  },
  {
    story: "US-39",
    action: "Keep a project out of the app",
    how: "The project's menu in the sidebar (Shift-F10 or the menu key): Exclude project…; then confirm",
    shortcuts: ["menu", "menuMove", "press", "close"],
  },
  {
    story: "US-40",
    action: "Restore a session or include a project again",
    how: "In Settings, Privacy: Tab to Restore or Include and press it",
    shortcuts: ["settings", "nextControl", "press"],
  },

  // 3.13 First run and settings.
  {
    story: "US-41",
    action: "Go through the first run",
    how: "Tab through each step and press Continue; Esc goes back a step",
    shortcuts: ["nextControl", "press", "close"],
  },
  {
    story: "US-43",
    action: "Change any setting",
    how: "Command-comma; Tab through its controls; Esc closes it",
    shortcuts: ["settings", "nextControl", "press", "choose", "close"],
  },
  {
    story: "US-44",
    action: "Copy diagnostics",
    how: "In Settings, Tab to Copy diagnostics and press it",
    shortcuts: ["settings", "nextControl", "press"],
  },
  {
    story: "D-88",
    action: "See every shortcut",
    how: "Command-/, or Show shortcuts in Settings; Esc closes the sheet",
    shortcuts: ["shortcuts", "close"],
  },
];

/**
 * The stories of §3 that ask nothing of the person: the app does them on
 * its own, or they are kept by the actions above.
 */
export const NO_ACTION: Readonly<Record<string, string>> = {
  "US-01": "The stores are found without setup",
  "US-02": "Claude Code sessions are read in full",
  "US-03": "Codex sessions are read in full",
  "US-04": "Sessions are classified by who started them",
  "US-05": "New and changed sessions appear on their own",
  "US-12": "Only what was typed shows as the person's",
  "US-20": "The app keeps running after its window closes",
  "US-21": "The archive keeps sessions the vendor deletes",
  "US-25": "Sessions are grouped by repository",
  "US-32": "Likely secrets are masked in what leaves the app",
  "US-42": "The app works with only Claude Code or only Codex",
};
