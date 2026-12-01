// What the interface calls each source it knows, and its agent.

type Known = {
  /** The product's name. */
  name: string;
  /** Its badge's two letters. */
  short: string;
  /** What its agent is called in a transcript. */
  agent: string;
};

const KNOWN: Record<string, Known> = {
  claudeCode: { name: "Claude Code", short: "CC", agent: "Claude" },
  codex: { name: "Codex", short: "CX", agent: "Codex" },
};

/** What the interface knows of `source`, if it is one it knows. */
export function knownSource(source: string): Known | undefined {
  return KNOWN[source];
}

/** What `source` is called: its product's name, or its id for one not known. */
export function sourceName(source: string): string {
  return knownSource(source)?.name ?? source;
}
