// Which session the messages around are in (US-09, US-11): the open
// transcript's, or a subagent's nested in it. The transcript provides it,
// and its messages read it, rather than each being handed it.

import { createContext } from "react";

import type { Source } from "../bridge/generated/Source";

/** A session, as the messages in it name it to the core. */
export type TranscriptSession = { source: Source; id: string };

/** The session whose messages are around. */
export const SessionContext = createContext<TranscriptSession>({
  source: "",
  id: "",
});
