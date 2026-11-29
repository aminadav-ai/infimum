# Infimum RT Node.js / TypeScript SDK (`@infimum/rt`)

Zero-dependency ESM + TypeScript SDK for executing Z3-verified `.ifw` capsules via `infimum-rt-serve` or `infimum-rt-exec`.

```ts
import { InfimumSidecarClient } from "@infimum/rt";

const client = new InfimumSidecarClient("http://127.0.0.1:8080");
const res = await client.execute("fintech_pricing", {
  amount: 100.0,
  discount_pct: 0.1,
  tax_rate: 0.2,
  currency: "EUR",
});
console.log(res.output); // { status: "ok", currency: "EUR", total_cents: 10800 }
console.log(res.audit.capsule_blake3, res.audit.fuel_consumed);
```
