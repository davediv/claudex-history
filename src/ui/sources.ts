// What the interface calls each source it knows, its icon and its agent.
import claudeIcon from "../assets/sources/claude-icon.svg";
import codexIcon from "../assets/sources/codex-icon.svg";

type Known = {
  /** The product's name. */
  name: string;
  /** Its badge's icon: the address of an image built into the app. */
  icon: string;
  /** What its agent is called in a transcript. */
  agent: string;
};

const KNOWN: Record<string, Known> = {
  claudeCode: { name: "Claude Code", icon: claudeIcon, agent: "Claude" },
  codex: { name: "Codex", icon: codexIcon, agent: "Codex" },
};

/** What the interface knows of `source`, if it is one it knows. */
export function knownSource(source: string): Known | undefined {
  return KNOWN[source];
}

/** What `source` is called: its product's name, or its id for one not known. */
export function sourceName(source: string): string {
  return knownSource(source)?.name ?? source;
}
