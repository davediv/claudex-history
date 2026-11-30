/** A session's title as the interface shows it, for one without a title too. */
export function sessionTitle(session: { title: string | null }): string {
  return session.title ?? "Untitled session";
}
