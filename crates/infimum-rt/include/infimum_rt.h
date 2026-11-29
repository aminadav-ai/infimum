/*
 * Copyright (c) 2026 Yehuda Aminadav
 * SPDX-License-Identifier: AGPL-3.0-only OR LicenseRef-Infimum-Commercial
 *
 * C ABI header for libinfimum_rt (Zero-GPU Headless B2B Capsule Runtime).
 */

#ifndef INFIMUM_RT_H
#define INFIMUM_RT_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/**
 * Execute an Infimum .ifw capsule under strict Z3/Ed25519/wasmi sandboxing.
 *
 * @param ifw_ptr       Pointer to raw .ifw capsule bytes.
 * @param ifw_len       Byte length of the .ifw capsule.
 * @param input_json    NUL-terminated UTF-8 JSON input string (or NULL for "{}").
 * @param secrets_json  Optional NUL-terminated JSON map of named/domain secrets:
 *                      {"api.stripe.com":{"value":"sk_...","header_name":"Authorization","header_prefix":"Bearer "}}
 *                      or NULL.
 * @param policy_json   Optional NUL-terminated JSON object overriding ExecutionPolicy
 *                      (max_fuel, max_memory_bytes, require_signature, require_z3_proved,
 *                      trusted_pubkeys, allowed_net_domains, max_http_requests, http_timeout_ms)
 *                      or NULL.
 * @return Newly allocated NUL-terminated UTF-8 JSON string containing ExecuteResult
 *         (including structured `audit` trail) or `{"ok":false,"error":"..."}`.
 *         MUST be freed with `infimum_rt_free_string`.
 */
char *infimum_rt_execute_json(
    const uint8_t *ifw_ptr,
    size_t ifw_len,
    const char *input_json,
    const char *secrets_json,
    const char *policy_json
);

/**
 * Free a NUL-terminated string returned by `infimum_rt_execute_json`.
 */
void infimum_rt_free_string(char *ptr);

#ifdef __cplusplus
}
#endif

#endif /* INFIMUM_RT_H */
