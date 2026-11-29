export interface EgressAuditEvent {
  domain: string;
  method: string;
  allowed: boolean;
  secret_injected: boolean;
  header_name: string | null;
  status_code: number | null;
  response_bytes: number;
  reason: string | null;
}

export interface AuditRecord {
  timestamp_unix_ms: number;
  capsule_blake3: string;
  passport_root_hash: string;
  passport_verified: boolean;
  passport_signer_pubkey: string | null;
  z3_obligations_proved: number;
  fuel_budget: number;
  fuel_consumed: number;
  memory_limit_bytes: number;
  peak_memory_bytes: number;
  duration_us: number;
  egress_events: EgressAuditEvent[];
  status: string;
  error: string | null;
}

export interface ExecuteResponse<T = unknown> {
  ok: boolean;
  output_json: string;
  output: T | null;
  error_code: number | null;
  fuel_consumed: number;
  elapsed_us: number;
  http_requests_made: number;
  passport_root_hash: string;
  audit: AuditRecord;
}

export class InfimumRtError extends Error {}

export class InfimumSidecarClient {
  constructor(baseUrl?: string, options?: { timeoutMs?: number });
  health(): Promise<{ status: string; capsules_loaded: number }>;
  listCapsules(): Promise<{ capsules: unknown[] }>;
  execute<T = unknown>(
    capsuleName: string,
    payload: Record<string, unknown> | string
  ): Promise<ExecuteResponse<T>>;
}

export class InfimumCliRuntime {
  constructor(binaryPath?: string);
  executeFile<T = unknown>(
    ifwPath: string,
    payload: Record<string, unknown> | string,
    options?: {
      fuel?: number;
      allowNet?: string[];
      pubkeys?: string[];
      requireSignature?: boolean;
      auditLog?: string;
    }
  ): Promise<ExecuteResponse<T>>;
}
