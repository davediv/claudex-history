import { describe, expect, it } from "vitest";

import EXPECTED from "../../fixtures/expected.json";
import { MASK_PLACEHOLDER, mockMask } from "./mock-mask";

const { planted, lookalikes } = EXPECTED.secrets;

/** How `cc-secrets` writes each planted secret: the AWS secret key is known
 * by its name alone. */
function written(format: string, secret: string): string {
  return format === "awsSecret" ? `AWS_SECRET_ACCESS_KEY=${secret}` : secret;
}

describe("the mock's secret masking, held to the core's rules", () => {
  it("masks every planted fixture secret", () => {
    const all = Object.entries(planted);
    expect(all).toHaveLength(8);
    for (const [format, secret] of all) {
      const masked = mockMask(written(format, secret));
      expect(masked, format).not.toContain(secret);
      expect(masked, format).toContain(MASK_PLACEHOLDER);
      const line = `config:\n  value = "${written(format, secret)}"\n`;
      expect(mockMask(line), format).not.toContain(secret);
    }
  });

  it("leaves the look-alikes and ordinary settings as they are", () => {
    for (const value of [
      lookalikes.commit,
      lookalikes.uuid,
      ...lookalikes.env,
    ]) {
      const line = `release_commit = "${value}" and request_id: ${value}`;
      expect(mockMask(line)).toBe(line);
    }
    const ordinary =
      "NODE_ENV=production\nPORT=8080\nLOG_LEVEL=debug\nmax_tokens: 4096\n" +
      "token_type: bearer\nsecret_name: harbor-tls\nPASSWORD_FILE=/run/pw\n" +
      "Token: rotate it today\nsorted(items, key=lambda x: x[1])\n" +
      'password: null\nAPI_KEY=$OPENAI_API_KEY\nif token == "": return\n';
    expect(mockMask(ordinary)).toBe(ordinary);
  });

  it("masks as the core does, case by case", () => {
    const cases: [string, string][] = [
      ["DB_PASSWORD=hunter22", "DB_PASSWORD=[masked secret]"],
      ["export STRIPE_KEY=abcd1234", "export STRIPE_KEY=[masked secret]"],
      ['"client_secret": "abc-def"', '"client_secret": "[masked secret]"'],
      ["password: hunter22", "password: [masked secret]"],
      ["apiKey = 'q8f3k2'", "apiKey = '[masked secret]'"],
      ["SECRET_KEY_BASE=f00dfeed", "SECRET_KEY_BASE=[masked secret]"],
      ["x-api-key: 9a8b7c6d5e", "x-api-key: [masked secret]"],
      [
        "run: DB_PASSWORD=hunter22 make",
        "run: DB_PASSWORD=[masked secret] make",
      ],
      [
        "Authorization: Bearer abcdefghij0123456789xyz",
        "Authorization: Bearer [masked secret]",
      ],
      [
        "postgres://harbor:s3cretpass@db.example.com/app",
        "postgres://harbor:[masked secret]@db.example.com/app",
      ],
      [
        "    13\t-----BEGIN RSA PRIVATE KEY-----\n    14\tMIIEvQIBADANBg\n    15\t-----END RSA PRIVATE KEY-----",
        "    13\t[masked secret]",
      ],
      [
        "OPENAI_API_KEY=sk-proj-0123456789abcdefghijklmn\nDB_PASSWORD=hunter22",
        "OPENAI_API_KEY=[masked secret]\nDB_PASSWORD=[masked secret]",
      ],
    ];
    for (const [text, masked] of cases) {
      expect(mockMask(text), text).toBe(masked);
      expect(mockMask(masked), masked).toBe(masked);
    }
  });
});
