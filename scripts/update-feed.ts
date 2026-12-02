// Serves a release feed on this Mac for the updater's debug override
// (FEAT-P5-001), so a development build's update check, prompt and refusal
// can be tried without a release. Every request is logged.
//
//   bun scripts/update-feed.ts                   lists 9.9.9, its download signed
//   bun scripts/update-feed.ts --version 0.1.0   lists another version; the
//                                                running one offers no update
//   bun scripts/update-feed.ts --bad-signature   its download's signature does
//                                                not verify, so Install refuses it
//   bun scripts/update-feed.ts --fail            the feed answers 503, a failed check
//   bun scripts/update-feed.ts --port 1431       the port, 1431 unless given
//
// Start the dev build with the two variables it prints:
//
//   CLAUDEX_UPDATE_FEED=http://127.0.0.1:1431/latest.json \
//   CLAUDEX_UPDATE_PUBKEY=… bun run dev:fixtures
//
// Only a debug build reads them; a release build always uses the feed and the
// key in tauri.conf.json. The downloads are signed with a throwaway key made
// on the first run and kept under the system's temporary folder, never in the
// repository, so the public key stays the same from one run to the next.
// A development build verifies a download that is signed properly and then
// stops, since it does not run from an app bundle there is to replace.

import {
  createHash,
  createPrivateKey,
  createPublicKey,
  generateKeyPairSync,
  type KeyObject,
  randomBytes,
  sign,
} from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import process from "node:process";
import { parseArgs } from "node:util";

const { values } = parseArgs({
  options: {
    version: { type: "string", default: "9.9.9" },
    port: { type: "string", default: "1431" },
    "bad-signature": { type: "boolean", default: false },
    fail: { type: "boolean", default: false },
  },
});
const version = values.version;
const port = Number(values.port);
if (!Number.isInteger(port) || port <= 0 || port > 65_535) {
  console.error(`--port ${values.port} is not a port.`);
  process.exit(1);
}

const folder = join(tmpdir(), "claudex-update-feed");
const keyFile = join(folder, "key.json");

/** A minisign key: its id, its secret half and its public half's bytes. */
type Key = { id: Buffer; secret: KeyObject; public: Buffer };

/** The throwaway signing key, made on the first run and kept for the next. */
function signingKey(): Key {
  if (!existsSync(keyFile)) {
    const { privateKey } = generateKeyPairSync("ed25519");
    mkdirSync(folder, { recursive: true });
    const saved = {
      id: randomBytes(8).toString("hex"),
      secret: privateKey.export({ format: "pem", type: "pkcs8" }),
    };
    writeFileSync(keyFile, JSON.stringify(saved), { mode: 0o600 });
  }
  const saved = JSON.parse(readFileSync(keyFile, "utf8")) as {
    id: string;
    secret: string;
  };
  const secret = createPrivateKey(saved.secret);
  const { x } = createPublicKey(secret).export({ format: "jwk" });
  if (!x) throw new Error(`${keyFile} holds no Ed25519 key.`);
  return {
    id: Buffer.from(saved.id, "hex"),
    secret,
    public: Buffer.from(x, "base64url"),
  };
}

const base64 = (bytes: Buffer | string) =>
  Buffer.from(bytes).toString("base64");

/**
 * The public key as the updater's configuration writes one: a minisign
 * public key file, in base64.
 */
function publicKey(key: Key): string {
  // minisign names a key by its id read as a little-endian number.
  const name = Buffer.from(key.id).reverse().toString("hex").toUpperCase();
  const bytes = Buffer.concat([Buffer.from("Ed"), key.id, key.public]);
  return base64(
    `untrusted comment: minisign public key: ${name}\n${base64(bytes)}\n`,
  );
}

/**
 * The minisign signature of `data`, prehashed as `tauri signer sign` makes
 * one and bound to `signedVersion`, in base64 as the feed carries it.
 */
function signature(
  key: Key,
  data: Buffer,
  file: string,
  signedVersion: string,
) {
  const hash = createHash("blake2b512").update(data).digest();
  const signed = sign(null, hash, key.secret);
  const trusted = `timestamp:${Math.floor(Date.now() / 1000)}\tfile:${file}\tversion:${signedVersion}`;
  const global = sign(
    null,
    Buffer.concat([signed, Buffer.from(trusted)]),
    key.secret,
  );
  const bytes = Buffer.concat([Buffer.from("ED"), key.id, signed]);
  return base64(
    `untrusted comment: signature from scripts/update-feed.ts\n${base64(bytes)}\ntrusted comment: ${trusted}\n${base64(global)}\n`,
  );
}

const key = signingKey();
const base = `http://127.0.0.1:${port}`;
const file = `claudex-history-${version}.app.tar.gz`;
const download = Buffer.from(
  `Claudex History ${version}: a test download from scripts/update-feed.ts.\n`,
);
// A bad signature is a good one, of other bytes than those served.
const signed = values["bad-signature"]
  ? Buffer.concat([download, Buffer.from("Not the download served.\n")])
  : download;
const platform = {
  url: `${base}/${file}`,
  signature: signature(key, signed, file, version),
};
const feed = {
  version,
  notes: `A test release from scripts/update-feed.ts.\n\n- Lists version ${version}.\n- Its download is ${values["bad-signature"] ? "signed wrong, so Install refuses it" : "signed with the feed's throwaway key"}.`,
  pub_date: new Date().toISOString(),
  platforms: { "darwin-aarch64": platform, "darwin-x86_64": platform },
};

Bun.serve({
  hostname: "127.0.0.1",
  port,
  fetch(request) {
    const path = new URL(request.url).pathname;
    console.log(`${new Date().toISOString()}  ${request.method} ${path}`);
    if (path === "/latest.json") {
      return values.fail
        ? new Response("The feed is down, as --fail asks.", { status: 503 })
        : Response.json(feed);
    }
    if (path === `/${file}`) {
      return new Response(download, {
        headers: { "content-type": "application/octet-stream" },
      });
    }
    return new Response("Not found.", { status: 404 });
  },
});

console.log(
  `Serving a feed listing ${version}${values["bad-signature"] ? ", its download signed wrong" : ""}${values.fail ? ", answering 503" : ""}.`,
);
console.log("Start the dev build with:\n");
console.log(`  CLAUDEX_UPDATE_FEED=${base}/latest.json \\`);
console.log(`  CLAUDEX_UPDATE_PUBKEY=${publicKey(key)} \\`);
console.log("  bun run dev:fixtures\n");
console.log("Requests (Ctrl+C stops the feed):");
