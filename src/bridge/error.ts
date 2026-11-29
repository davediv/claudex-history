/** A command that failed in the core, with the core's message. */
export class BridgeError extends Error {
  override readonly name = "BridgeError";

  constructor(
    /** The command that failed. */
    readonly command: string,
    message: string,
  ) {
    super(message);
  }

  /** The error for `command` from whatever its call rejected with. */
  static from(command: string, reason: unknown): BridgeError {
    if (reason instanceof BridgeError) return reason;
    return new BridgeError(command, messageOf(reason));
  }
}

function messageOf(reason: unknown): string {
  if (typeof reason === "string") return reason;
  if (
    typeof reason === "object" &&
    reason !== null &&
    "message" in reason &&
    typeof reason.message === "string"
  ) {
    return reason.message;
  }
  return String(reason);
}
