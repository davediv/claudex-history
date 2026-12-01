// The quick-search hotkey (US-18): recorded from a key press, saved in the
// form the core's shortcut plugin reads ("Alt+Shift+Space"), and shown the
// way macOS writes shortcuts (⌥⇧Space).

/** Each modifier: its name in a hotkey and its symbol, in macOS's order. */
const MODIFIERS = [
  {
    name: "Control",
    symbol: "⌃",
    held: (event: KeyboardEvent) => event.ctrlKey,
  },
  { name: "Alt", symbol: "⌥", held: (event: KeyboardEvent) => event.altKey },
  {
    name: "Shift",
    symbol: "⇧",
    held: (event: KeyboardEvent) => event.shiftKey,
  },
  { name: "Super", symbol: "⌘", held: (event: KeyboardEvent) => event.metaKey },
] as const;

/** Other names the core reads for each modifier. */
const ALIASES: Record<string, string> = {
  ctrl: "Control",
  control: "Control",
  alt: "Alt",
  option: "Alt",
  shift: "Shift",
  super: "Super",
  cmd: "Super",
  command: "Super",
  meta: "Super",
  commandorcontrol: "Super",
  cmdorctrl: "Super",
};

/** Keys that are only modifiers, which do not finish a shortcut. */
const MODIFIER_CODES = /^(Shift|Control|Alt|Meta|OS|CapsLock|Fn)/;

/**
 * The hotkey a key press makes, or null while only modifiers are held. The
 * key is named by its place on the keyboard, so Option does not change it.
 */
export function hotkeyFromEvent(
  event: Pick<
    KeyboardEvent,
    "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey"
  >,
): string | null {
  if (!event.code || MODIFIER_CODES.test(event.code)) return null;
  const held = MODIFIERS.filter((modifier) =>
    modifier.held(event as KeyboardEvent),
  ).map((modifier) => modifier.name);
  return [...held, event.code].join("+");
}

/** `hotkey` as macOS writes it: ⌃⌥⇧⌘ then the key. */
export function hotkeyLabel(hotkey: string): string {
  const parts = hotkey.split("+").filter(Boolean);
  const key = parts.at(-1) ?? "";
  const held = new Set(
    parts.slice(0, -1).map((part) => ALIASES[part.toLowerCase()] ?? part),
  );
  const symbols = MODIFIERS.filter((modifier) => held.has(modifier.name))
    .map((modifier) => modifier.symbol)
    .join("");
  return `${symbols}${keyLabel(key)}`;
}

function keyLabel(code: string): string {
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit\d$/.test(code)) return code.slice(5);
  const named: Record<string, string> = {
    Space: "Space",
    Enter: "Return",
    Escape: "Esc",
    Backspace: "⌫",
    Tab: "⇥",
    ArrowUp: "↑",
    ArrowDown: "↓",
    ArrowLeft: "←",
    ArrowRight: "→",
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
  return named[code] ?? code;
}
