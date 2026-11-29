import { execFile } from "node:child_process";
import { promisify } from "node:util";

const execFileAsync = promisify(execFile);

export class InfimumRtError extends Error {
  constructor(message, cause) {
    super(message, cause ? { cause } : undefined);
    this.name = "InfimumRtError";
  }
}

/**
 * Zero-dependency HTTP client for `infimum-rt-serve`.
 */
export class InfimumSidecarClient {
  /**
   * @param {string} [baseUrl="http://127.0.0.1:8080"]
   * @param {{ timeoutMs?: number }} [options]
   */
  constructor(baseUrl = "http://127.0.0.1:8080", options = {}) {
    this.baseUrl = baseUrl.replace(/\/+$/, "");
    this.timeoutMs = options.timeoutMs ?? 10_000;
  }

  async health() {
    return this._request("GET", "/healthz");
  }

  async listCapsules() {
    return this._request("GET", "/v1/capsules");
  }

  /**
   * Execute a pre-loaded `.ifw` capsule by name.
   * @param {string} capsuleName
   * @param {Record<string, unknown> | string} payload
   */
  async execute(capsuleName, payload) {
    const body = typeof payload === "string" ? payload : JSON.stringify(payload);
    const encoded = encodeURIComponent(capsuleName);
    const data = await this._request("POST", `/v1/execute/${encoded}`, body);
    return {
      ...data,
      output: data.output_json ? JSON.parse(data.output_json) : null,
    };
  }

  async _request(method, path, body) {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), this.timeoutMs);
    try {
      const resp = await fetch(`${this.baseUrl}${path}`, {
        method,
        headers: {
          "Content-Type": "application/json",
          Accept: "application/json",
        },
        body,
        signal: controller.signal,
      });
      const text = await resp.text();
      if (!resp.ok) {
        throw new InfimumRtError(`HTTP ${resp.status}: ${text}`);
      }
      return JSON.parse(text);
    } catch (err) {
      if (err instanceof InfimumRtError) throw err;
      throw new InfimumRtError(`Infimum sidecar request failed: ${err.message}`, err);
    } finally {
      clearTimeout(timer);
    }
  }
}

/**
 * Local CLI runner wrapper for `infimum-rt-exec` (useful for scripts & CI pipelines).
 */
export class InfimumCliRuntime {
  /**
   * @param {string} [binaryPath="infimum-rt-exec"]
   */
  constructor(binaryPath = "infimum-rt-exec") {
    this.binaryPath = binaryPath;
  }

  /**
   * @param {string} ifwPath
   * @param {Record<string, unknown> | string} payload
   * @param {{ fuel?: number, allowNet?: string[], pubkeys?: string[], requireSignature?: boolean, auditLog?: string }} [options]
   */
  async executeFile(ifwPath, payload, options = {}) {
    const input = typeof payload === "string" ? payload : JSON.stringify(payload);
    const args = [ifwPath, "--input", input];
    if (options.fuel != null) args.push("--fuel", String(options.fuel));
    if (options.requireSignature) args.push("--require-signature");
    if (options.auditLog) args.push("--audit-log", options.auditLog);
    for (const d of options.allowNet ?? []) args.push("--allow-net", d);
    for (const k of options.pubkeys ?? []) args.push("--pubkey", k);

    try {
      const { stdout } = await execFileAsync(this.binaryPath, args, { maxBuffer: 4 * 1024 * 1024 });
      const data = JSON.parse(stdout);
      return {
        ...data,
        output: data.output_json ? JSON.parse(data.output_json) : null,
      };
    } catch (err) {
      throw new InfimumRtError(err.stderr || err.message, err);
    }
  }
}
