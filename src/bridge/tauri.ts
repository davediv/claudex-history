// The only module that talks to the Tauri runtime; a lint rule keeps every
// other module on the bridge client.
import { invoke, type InvokeArgs } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";

import { type Backend, type Command, COMMANDS } from "./backend";
import { BridgeError } from "./error";

async function call<T>(command: Command, args?: InvokeArgs): Promise<T> {
  const name = COMMANDS[command];
  try {
    return await invoke<T>(name, args);
  } catch (reason) {
    throw BridgeError.from(name, reason);
  }
}

/** The backend that calls the Rust core. */
export function createTauriBackend(): Backend {
  return {
    appInfo: () => call("appInfo"),
    libraryProblem: () => call("libraryProblem"),
    indexStatus: () => call("indexStatus"),
    sessionPage: (filter, project, offset, limit, chips) =>
      call("sessionPage", { filter, project, offset, limit, chips }),
    chipValues: (kind, prefix) => call("chipValues", { kind, prefix }),
    panelShown: () => call("panelShown"),
    hidePanel: () => call("hidePanel"),
    openHit: (hit) => call("openHit", { hit }),
    projects: (filter) => call("projects", { filter }),
    sessionDetail: (source, id) => call("sessionDetail", { source, id }),
    transcriptPage: (source, id, context, offset, limit) =>
      call("transcriptPage", { source, id, context, offset, limit }),
    unrecognisedRecords: (source, id) =>
      call("unrecognisedRecords", { source, id }),
    subagents: (source, id) => call("subagents", { source, id }),
    transcriptFind: (source, id, context, query) =>
      call("transcriptFind", { source, id, context, query }),
    transcriptMessage: (source, id, order) =>
      call("transcriptMessage", { source, id, order }),
    messageMarkdown: (source, id, order) =>
      call("messageMarkdown", { source, id, order }),
    panelCopy: (source, id, order, part) =>
      call("panelCopy", { source, id, order, part }),
    usageStats: (query) => call("usageStats", { query }),
    activity: (range) => call("activity", { range }),
    projectTimeline: (filter, project) =>
      call("projectTimeline", { filter, project }),
    setStarred: (source, id, starred) =>
      call("setStarred", { source, id, starred }),
    addTag: (source, id, tag) => call("addTag", { source, id, tag }),
    removeTag: (source, id, tag) => call("removeTag", { source, id, tag }),
    markCounts: (filter) => call("markCounts", { filter }),
    terminals: () => call("terminals"),
    resumeSession: (source, id) => call("resumeSession", { source, id }),
    resumeCommand: (source, id) => call("resumeCommand", { source, id }),
    openInDesktop: (source, id) => call("openInDesktop", { source, id }),
    sessionMarkdown: (source, id, options) =>
      call("sessionMarkdown", { source, id, options }),
    saveSessionMarkdown: (source, id, options) =>
      call("saveSessionMarkdown", { source, id, options }),
    rebuildIndex: () => call("rebuildIndex"),
    storage: () => call("storage"),
    diagnostics: () => call("diagnostics"),
    purgeArchive: () => call("purgeArchive"),
    vendorRetention: () => call("vendorRetention"),
    pickFolder: () => call("pickFolder"),
    extraFolders: () => call("extraFolders"),
    addFolder: (path) => call("addFolder", { path }),
    removeFolder: (path) => call("removeFolder", { path }),
    removeSession: (source, id) => call("removeSession", { source, id }),
    removedSessions: () => call("removedSessions"),
    restoreSession: (source, id) => call("restoreSession", { source, id }),
    projectSessionCount: (project) => call("projectSessionCount", { project }),
    excludeProject: (project) => call("excludeProject", { project }),
    excludedProjects: () => call("excludedProjects"),
    includeProject: (root) => call("includeProject", { root }),
    search: (query) => call("search", { query }),
    transcriptPosition: (source, id, context, order) =>
      call("transcriptPosition", { source, id, context, order }),
    settings: () => call("settings"),
    updateSettings: (changes) => call("updateSettings", { changes }),
    hotkeyProblem: () => call("hotkeyProblem"),
    updateOffer: () => call("updateOffer"),
    checkForUpdate: () => call("checkForUpdate"),
    dismissUpdate: () => call("dismissUpdate"),
    installUpdate: () => call("installUpdate"),
    async openUrl(url) {
      try {
        await openUrl(url);
      } catch (reason) {
        throw BridgeError.from(COMMANDS.openUrl, reason);
      }
    },
    listen: (event, handler) =>
      listen<Parameters<typeof handler>[0]>(event, ({ payload }) =>
        handler(payload),
      ),
  };
}
