// Every keyboard shortcut in the app (NFR-12, D-88), in one registry: the
// code that binds a key asks it whether a key press is that shortcut, the
// controls name their shortcuts from it (aria-keyshortcuts), and the
// shortcut sheet lists it. A shortcut changed here changes everywhere, so
// the sheet cannot go stale.
//
// Keys are written as aria-keyshortcuts writes them: modifiers first
// ("Control", "Alt", "Shift", "Meta", which is Command), then the key as a
// key press names it ("K", ",", "Enter", "ArrowDown", "Space").

/** Where a shortcut works, as the sheet groups them, in the sheet's order. */
export const PLACES = [
  "Anywhere in the window",
  "Search field",
  "Session list",
  "Transcript",
  "Menus and dialogs",
  "Choices, dividers and charts",
  "Quick-search panel",
] as const;

export type Place = (typeof PLACES)[number];

export type Shortcut = {
  /** What it does, as the sheet says it. */
  action: string;
  place: Place;
  /** The keys that do it: each one alone, as alternatives. */
  keys: readonly string[];
  /**
   * The standard macOS command it is, for a shortcut that means here what
   * it means in every Mac app, such as Find for Command-F.
   */
  standard?: string;
};

const shortcuts = {
  // Anywhere in the window.
  focusSearch: {
    action: "Go to the search field",
    place: "Anywhere in the window",
    keys: ["Meta+K"],
  },
  settings: {
    action: "Open Settings",
    place: "Anywhere in the window",
    keys: ["Meta+,"],
    standard: "Settings",
  },
  toggleSidebar: {
    action: "Show or hide the sidebar",
    place: "Anywhere in the window",
    keys: ["Control+Meta+S"],
    standard: "Show or hide the sidebar",
  },
  shortcuts: {
    action: "Show these keyboard shortcuts",
    place: "Anywhere in the window",
    keys: ["Meta+/"],
  },
  nextControl: {
    action: "Go to the next or previous control",
    place: "Anywhere in the window",
    keys: ["Tab", "Shift+Tab"],
  },
  press: {
    action:
      "Press the focused control: open a session or project, expand a tool call or a subagent",
    place: "Anywhere in the window",
    keys: ["Enter", "Space"],
  },
  menu: {
    action:
      "Open the focused session's or project's menu: star, tags, resume, remove, exclude",
    place: "Anywhere in the window",
    keys: ["Shift+F10", "ContextMenu"],
  },

  // The search field.
  searchMove: {
    action: "Move through the hits, or the suggestions",
    place: "Search field",
    keys: ["ArrowDown", "ArrowUp"],
  },
  searchOpen: {
    action: "Open the hit on its message, or take the suggestion",
    place: "Search field",
    keys: ["Enter"],
  },
  searchTake: {
    action: "Take the suggestion",
    place: "Search field",
    keys: ["Tab"],
  },
  searchChipOff: {
    action: "Take off the last filter, at the start of the field",
    place: "Search field",
    keys: ["Backspace"],
  },
  searchClear: {
    action: "Clear the search and go back to the list",
    place: "Search field",
    keys: ["Escape"],
  },

  // The session list and a project's timeline.
  listMove: {
    action: "Open the next or previous session",
    place: "Session list",
    keys: ["ArrowDown", "ArrowUp"],
  },
  listPage: {
    action: "Move a page down or up",
    place: "Session list",
    keys: ["PageDown", "PageUp"],
  },
  listEnds: {
    action: "Go to the first or last session",
    place: "Session list",
    keys: ["Home", "End"],
  },
  resume: {
    action: "Resume the session in your terminal",
    place: "Session list",
    keys: ["Meta+Enter"],
  },
  remove: {
    action: "Remove the session from Claudex History",
    place: "Session list",
    keys: ["Backspace", "Delete"],
  },

  // The open transcript.
  find: {
    action: "Find in the transcript",
    place: "Transcript",
    keys: ["Meta+F"],
    standard: "Find",
  },
  findNext: {
    action: "Go to the next match",
    place: "Transcript",
    keys: ["Enter"],
  },
  findPrevious: {
    action: "Go to the previous match",
    place: "Transcript",
    keys: ["Shift+Enter"],
  },
  findClose: {
    action: "Close Find, going back to where you were",
    place: "Transcript",
    keys: ["Escape"],
  },

  // Menus and dialogs.
  menuMove: {
    action: "Move through a menu's items",
    place: "Menus and dialogs",
    keys: ["ArrowDown", "ArrowUp"],
  },
  close: {
    action:
      "Close the menu or dialog, going back to where you were; in the first run, go back a step",
    place: "Menus and dialogs",
    keys: ["Escape"],
  },

  // Choices, pane dividers and the activity chart.
  choose: {
    action: "Change a choice, such as the theme or which sessions are listed",
    place: "Choices, dividers and charts",
    keys: ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"],
  },
  resizePane: {
    action:
      "Narrow or widen a pane, on its divider; Home and End for its limits",
    place: "Choices, dividers and charts",
    keys: ["ArrowLeft", "ArrowRight", "Home", "End"],
  },
  chartMove: {
    action:
      "Move through the activity chart's days: a day by Up and Down, a week by Left and Right",
    place: "Choices, dividers and charts",
    keys: ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Home", "End"],
  },

  // The quick-search panel, which its own hotkey opens over any app.
  panelMove: {
    action: "Move through the hits",
    place: "Quick-search panel",
    keys: ["ArrowDown", "ArrowUp"],
  },
  panelOpen: {
    action: "Open the hit in the main window",
    place: "Quick-search panel",
    keys: ["Enter"],
  },
  panelResume: {
    action: "Resume the hit's session in your terminal",
    place: "Quick-search panel",
    keys: ["Meta+Enter"],
  },
  panelCopy: {
    action: "Copy the hit's message",
    place: "Quick-search panel",
    keys: ["Meta+C"],
    standard: "Copy",
  },
  panelHide: {
    action: "Hide the panel",
    place: "Quick-search panel",
    keys: ["Escape"],
  },
} satisfies Record<string, Shortcut>;

export type ShortcutId = keyof typeof shortcuts;

/** Every shortcut, by its id. */
export const SHORTCUTS: Readonly<Record<ShortcutId, Shortcut>> = shortcuts;

/** The modifiers a key names, and its key. */
type Combination = {
  key: string;
  meta: boolean;
  control: boolean;
  alt: boolean;
  shift: boolean;
};

/** `keys`, such as "Control+Meta+S", taken apart. */
export function combination(keys: string): Combination {
  // The key itself may be "+", so it is what follows the last modifier.
  const parts = keys.split("+");
  const key = parts.pop() || "+";
  const held = new Set(parts);
  return {
    key,
    meta: held.has("Meta"),
    control: held.has("Control"),
    alt: held.has("Alt"),
    shift: held.has("Shift"),
  };
}

/** What a key press names the key `key` names: " " for Space. */
const pressed = (key: string) => (key === "Space" ? " " : key);

type KeyPress = Pick<
  KeyboardEvent,
  "key" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey"
>;

/**
 * Whether `event` is the shortcut `id`: one of its keys, with exactly its
 * modifiers held. A letter matches in either case.
 */
export function isShortcut(id: ShortcutId, event: KeyPress): boolean {
  return SHORTCUTS[id].keys.some((keys) => {
    const wanted = combination(keys);
    return (
      event.metaKey === wanted.meta &&
      event.ctrlKey === wanted.control &&
      event.altKey === wanted.alt &&
      event.shiftKey === wanted.shift &&
      event.key.toLowerCase() === pressed(wanted.key).toLowerCase()
    );
  });
}

/** The shortcut `id` for a control's aria-keyshortcuts. */
export function ariaKeys(id: ShortcutId): string {
  return SHORTCUTS[id].keys.join(" ");
}

/** Each modifier's symbol and spoken name, in the order macOS writes them. */
const MODIFIERS = [
  { held: "control", symbol: "⌃", name: "Control" },
  { held: "alt", symbol: "⌥", name: "Option" },
  { held: "shift", symbol: "⇧", name: "Shift" },
  { held: "meta", symbol: "⌘", name: "Command" },
] as const;

/** Keys that are not written as they are named: shown, and spoken. */
const NAMED: Record<string, [shown: string, spoken: string]> = {
  Enter: ["↩", "Return"],
  Escape: ["Esc", "Escape"],
  Tab: ["⇥", "Tab"],
  Space: ["Space", "Space"],
  Backspace: ["⌫", "Delete"],
  Delete: ["⌦", "Forward Delete"],
  ArrowUp: ["↑", "Up Arrow"],
  ArrowDown: ["↓", "Down Arrow"],
  ArrowLeft: ["←", "Left Arrow"],
  ArrowRight: ["→", "Right Arrow"],
  PageUp: ["Page Up", "Page Up"],
  PageDown: ["Page Down", "Page Down"],
  ContextMenu: ["Menu", "Menu key"],
  ",": [",", "Comma"],
  "/": ["/", "Slash"],
};

/**
 * `keys` as macOS writes a shortcut, such as "⌃⌘S", and as it is read out,
 * such as "Control Command S".
 */
export function keysLabel(keys: string): { shown: string; spoken: string } {
  const parts = combination(keys);
  const held = MODIFIERS.filter((modifier) => parts[modifier.held]);
  const [shown, spoken] = NAMED[parts.key] ?? [
    parts.key.toUpperCase(),
    parts.key.toUpperCase(),
  ];
  return {
    shown: held.map((modifier) => modifier.symbol).join("") + shown,
    spoken: [...held.map((modifier) => modifier.name), spoken].join(" "),
  };
}

/** The modifiers the core's hotkeys name, as the registry names them. */
const HOTKEY_MODIFIERS: Record<string, string> = {
  control: "Control",
  ctrl: "Control",
  alt: "Alt",
  option: "Alt",
  shift: "Shift",
  super: "Meta",
  meta: "Meta",
  cmd: "Meta",
  command: "Meta",
};

/** Keys the core names by their place that are written as characters. */
const HOTKEY_CODES: Record<string, string> = {
  Comma: ",",
  Period: ".",
  Slash: "/",
  Semicolon: ";",
  Quote: "'",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "\\",
  Minus: "-",
  Equal: "=",
  Backquote: "`",
};

/**
 * The quick-search hotkey, as the settings hold it for the core
 * ("Alt+Shift+Space", "Control+Alt+KeyK"), in the registry's notation
 * ("Alt+Shift+Space", "Control+Alt+K").
 */
export function hotkeyKeys(hotkey: string): string {
  const parts = hotkey.split("+").filter(Boolean);
  const code = parts.pop() ?? "";
  const key =
    /^Key([A-Z])$/.exec(code)?.[1] ??
    /^Digit(\d)$/.exec(code)?.[1] ??
    HOTKEY_CODES[code] ??
    code;
  const held = parts.map(
    (part) => HOTKEY_MODIFIERS[part.toLowerCase()] ?? part,
  );
  return [...held, key].join("+");
}
