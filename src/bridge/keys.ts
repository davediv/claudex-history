/** The key a session goes by in the interface: its source and id (D-75). */
export function sessionKey(session: { source: string; id: string }): string {
  return `${session.source}:${session.id}`;
}
