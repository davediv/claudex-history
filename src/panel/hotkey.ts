// The quick-search hotkey (US-18), recorded from a key press in the form the
// core's shortcut plugin reads ("Alt+Shift+Space"). The registry's
// hotkeyKeys and Keys show it as macOS writes shortcuts (⌥⇧Space).

/** A key press, as much of it as a hotkey is made of. */
type HotkeyPress = Pick<
  KeyboardEvent,
  "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey"
>;

/** Each modifier, as a hotkey names it, in macOS's order. */
const MODIFIERS = [
  { name: "Control", held: (event: HotkeyPress) => event.ctrlKey },
  { name: "Alt", held: (event: HotkeyPress) => event.altKey },
  { name: "Shift", held: (event: HotkeyPress) => event.shiftKey },
  { name: "Super", held: (event: HotkeyPress) => event.metaKey },
] as const;

/** Keys that are only modifiers, which do not finish a shortcut. */
const MODIFIER_CODES = /^(Shift|Control|Alt|Meta|OS|CapsLock|Fn)/;

/**
 * The hotkey a key press makes, or null while only modifiers are held. The
 * key is named by its place on the keyboard, so Option does not change it.
 */
export function hotkeyFromEvent(event: HotkeyPress): string | null {
  if (!event.code || MODIFIER_CODES.test(event.code)) return null;
  const held = MODIFIERS.filter((modifier) => modifier.held(event)).map(
    (modifier) => modifier.name,
  );
  return [...held, event.code].join("+");
}
