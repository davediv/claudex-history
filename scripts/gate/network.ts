// NFR-07 shown from the code: the only code in the app that can open a
// network connection is the updater's. A dependency check finds every
// network client the core is built from and the path that brings it in; a
// source check finds no request in the interface, by its lint rules. The
// core's own source is checked by its test
// `update::tests::only_the_updater_can_reach_the_network`, and the
// interface's content security policy and permissions by the test beside
// it, which the tests step runs.

import { spawnSync } from "node:child_process";
import { relative } from "node:path";
import { NO_REQUEST } from "../../eslint.config.js";
import { type Check, TARGETS, check, manifest, output, root } from "./shared";

/** The updater, the one part of the app that may make a request (D-66). */
const UPDATER = "tauri-plugin-updater";

/** Crates that make network requests: HTTP, TLS and WebSocket clients. */
const CLIENTS = [
  "reqwest",
  "hyper",
  "hyper-util",
  "hyper-rustls",
  "h2",
  "h3",
  "rustls",
  "tokio-rustls",
  "native-tls",
  "tokio-native-tls",
  "hyper-tls",
  "openssl",
  "ureq",
  "isahc",
  "curl",
  "attohttpc",
  "tungstenite",
  "tokio-tungstenite",
  "surf",
  "quinn",
  "hickory-resolver",
];

/** The packages the core is built from for `target`, leaving out what only `prune` brings. */
function packages(target: string, prune?: string): Set<string> {
  const args = [
    "tree",
    "--manifest-path",
    manifest,
    "-e",
    "normal",
    "--target",
    target,
    "--prefix",
    "none",
    "--format",
    "{p}",
    ...(prune ? ["--prune", prune] : []),
  ];
  const lines = output("cargo", args).split("\n");
  return new Set(lines.map((line) => line.split(" ")[0]).filter(Boolean));
}

/** Every network client in the core's dependencies comes in through the updater alone. */
export function dependencyCheck(): Check {
  const found = TARGETS.map((target) => {
    const all = packages(target);
    const rest = packages(target, UPDATER);
    return {
      target,
      underUpdater: CLIENTS.filter((name) => all.has(name)),
      elsewhere: CLIENTS.filter((name) => rest.has(name)),
    };
  });
  const elsewhere = found.flatMap(({ target, elsewhere }) =>
    elsewhere.map((name) => `${name} (${target})`),
  );
  // reqwest is the updater's client: were it missing, the list above would
  // no longer name what the updater uses, and the check would prove nothing.
  const sound = found.every(({ underUpdater }) =>
    underUpdater.includes("reqwest"),
  );
  const name = "network clients come only through the updater (dependencies)";
  if (elsewhere.length > 0) {
    return check(
      "NFR-07",
      name,
      false,
      `reached without ${UPDATER}: ${elsewhere.join(", ")}`,
    );
  }
  if (!sound) {
    return check(
      "NFR-07",
      name,
      false,
      `reqwest is not under ${UPDATER}: update CLIENTS`,
    );
  }
  const clients = found[0].underUpdater.join(", ");
  return check(
    "NFR-07",
    name,
    true,
    `${clients}: only under ${UPDATER}, on ${TARGETS.join(" and ")}`,
  );
}

/** The interface makes no request: its lint rules find no network call in its code. */
export function interfaceSourceCheck(): Check {
  // ESLint exits with 1 when any rule is broken, which still gives a report.
  const lint = spawnSync("bunx", ["eslint", "--format", "json", "src"], {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  if (lint.status !== 0 && lint.status !== 1) {
    throw new Error(`eslint failed: ${lint.stderr || lint.error?.message}`);
  }
  const report = JSON.parse(lint.stdout) as {
    filePath: string;
    messages: { message: string; line: number }[];
  }[];
  const found = report.flatMap(({ filePath, messages }) =>
    messages
      // ESLint puts the rule's own words before the message.
      .filter(({ message }) => message.endsWith(NO_REQUEST))
      .map(({ line }) => `${relative(root, filePath)}:${line}`),
  );
  return check(
    "NFR-07",
    "the interface makes no request (source)",
    found.length === 0,
    found.length === 0
      ? "no network call the lint rules forbid (eslint.config.js)"
      : `found: ${found.join(", ")}`,
  );
}
