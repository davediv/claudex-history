/**
 * Puts `text` on the clipboard. When macOS or the web view refuses it, the
 * promise rejects with a reason a person can read, rather than the web
 * view's own.
 */
export async function copyText(text: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    throw new Error("The clipboard could not be written to. Try again.");
  }
}
