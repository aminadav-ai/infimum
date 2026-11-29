import test from "node:test";
import assert from "node:assert/strict";
import http from "node:http";
import { InfimumSidecarClient } from "../index.mjs";

test("InfimumSidecarClient executes capsule and parses output + audit", async () => {
  const server = http.createServer((req, res) => {
    if (req.method === "GET" && req.url === "/healthz") {
      res.writeHead(200, { "Content-Type": "application/json" });
      res.end(JSON.stringify({ status: "ok", capsules_loaded: 1 }));
      return;
    }
    if (req.method === "POST" && req.url === "/v1/execute/fintech_pricing") {
      res.writeHead(200, { "Content-Type": "application/json" });
      res.end(
        JSON.stringify({
          ok: true,
          output_json: JSON.stringify({ status: "ok", total_cents: 10800 }),
          error_code: null,
          fuel_consumed: 5409,
          elapsed_us: 390,
          http_requests_made: 0,
          passport_root_hash: "abcd",
          audit: {
            timestamp_unix_ms: 1700000000000,
            capsule_blake3: "0".repeat(64),
            passport_root_hash: "abcd",
            passport_verified: true,
            passport_signer_pubkey: "1".repeat(64),
            z3_obligations_proved: 261,
            fuel_budget: 5000000,
            fuel_consumed: 5409,
            memory_limit_bytes: 2097152,
            peak_memory_bytes: 524288,
            duration_us: 390,
            egress_events: [],
            status: "ok",
            error: null,
          },
        })
      );
      return;
    }
    res.writeHead(404);
    res.end();
  });

  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address();
  try {
    const client = new InfimumSidecarClient(`http://127.0.0.1:${port}`);
    const h = await client.health();
    assert.equal(h.status, "ok");
    const r = await client.execute("fintech_pricing", { amount: 100.0 });
    assert.equal(r.ok, true);
    assert.equal(r.output.total_cents, 10800);
    assert.equal(r.audit.z3_obligations_proved, 261);
  } finally {
    server.close();
  }
});
