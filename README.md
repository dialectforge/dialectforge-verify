# DialectForge Verify — Client SDK

Module isolation for proof checkers. One bug shouldn't break all trust.

**Version:** 0.2.0

## What's New in 0.2

- **Stable `context_id`.** The SDK now derives your context id deterministically
  from your API key, so it survives both client and server restarts. In 0.1,
  every `init()` minted a fresh random context, which meant a server restart
  silently destroyed your dependency graph. Upgrading requires no code changes.
- **`InitResult.reloaded` flag.** `init()` now tells you whether the server
  recovered your context from disk (`true`) or created it fresh (`false`).
- **Typed errors.** `DFVError` replaces stringly-typed errors, so you can
  pattern-match on `DialectFault`, `TerminalFault`, `RevokedFault`, `Api`,
  `Transport`, and `NotInitialized`.
- **Default base URL.** `DFVerifyClient::new(api_key)` now points at
  `https://verify.dialectforge.com` out of the box. Use `.with_base_url(...)`
  for on-prem or staging.
- **Health check.** `client.health()` pings `/health` without auth.
- **Observer modules.** `register_observer(id)` registers an observe-bond
  module (e.g. an LLM) that can read but not write; writes raise `TerminalFault`.

## Quick Start

### 1. Add to your Cargo.toml

```toml
[dependencies]
dialectforge-verify = "0.2"
tokio = { version = "1", features = ["full"] }
```

### 2. Initialize

```rust
use dialectforge_verify::DFVerifyClient;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut client = DFVerifyClient::new("YOUR-API-KEY");
    let init = client.init().await?;
    println!("Context id: {}", init.context_id);
    println!("Reloaded from disk: {}", init.reloaded);
    Ok(())
}
```

Default base URL is `https://verify.dialectforge.com`. To point elsewhere:

```rust
let mut client = DFVerifyClient::new("YOUR-API-KEY")
    .with_base_url("https://verify.internal.example.com");
```

### 3. Register your proof checker modules

```rust
client.register_module("equality").await?;
client.register_module("typechecker").await?;
client.register_module("consistency").await?;
```

Observer modules (LLMs, unverified fallbacks — read-only):

```rust
client.register_observer("llm_tactic").await?;
```

### 4. Add verification at module boundaries

Wherever one module calls another in your proof checker, add one line:

```rust
// Before the actual call:
client.check("typechecker", "equality", /* is_write = */ false).await?;
```

Cross-module reads are allowed. Cross-module writes raise `DFVError::DialectFault`.
Any write from an observer raises `DFVError::TerminalFault`. Calls into a revoked
module raise `DFVError::RevokedFault`.

### 5. Register verified theorems

After each successful proof, register the theorem with its dependencies:

```rust
client.register_theorem(
    "t1",                    // unique ID
    "Nat.add_comm",          // human-readable name
    "equality",              // verifying module
    vec![],                  // dependency theorem IDs
).await?;

client.register_theorem(
    "t5", "Sort.correct", "typechecker", vec!["t1".into()],
).await?;
```

### 6. When a bug is found — surgical revocation

```rust
let report = client.revoke("equality", "Soundness bug in eq comparison").await?;
println!("Directly scarred:     {}", report.directly_scarred);
println!("Transitively scarred: {}", report.transitively_scarred);
println!("Preserved:            {}", report.preserved);
```

Only theorems whose lineage includes the revoked module's seed get scarred.
Everything else stays clean. The scar survives server restarts — lineage is
persisted.

## Error Handling

All fallible methods return `DFVResult<T> = Result<T, DFVError>`.

```rust
use dialectforge_verify::DFVError;

match client.check("a", "b", true).await {
    Ok(()) => { /* allowed */ }
    Err(DFVError::DialectFault(msg))  => { /* cross-module write blocked */ }
    Err(DFVError::TerminalFault(msg)) => { /* observer tried to write */ }
    Err(DFVError::RevokedFault(msg))  => { /* target module was revoked */ }
    Err(DFVError::Api { status, message }) => { /* HTTP >= 400 */ }
    Err(DFVError::Transport(msg))     => { /* network/TLS/timeout */ }
    Err(DFVError::NotInitialized)     => { /* forgot to call init() */ }
    Err(DFVError::BadResponse(msg))   => { /* server response didn't parse */ }
}
```

## Context Stability

The context id is `"ctx_" + first 8 bytes of SHA-256("dfverify-v0.2-ctx:" || api_key)`.
Same API key always yields the same context id. You can inspect it before `init()`:

```rust
let client = DFVerifyClient::new("YOUR-API-KEY");
println!("Will use context: {}", client.stable_context_id());
```

This means:

- Restarting your application: no change — same key, same context, same modules.
- Restarting our server: your context is reloaded from disk, `init().reloaded == true`.
- Rotating your API key: you get a fresh context. Register modules again.

## Health Check

```rust
let h = client.health().await?;
println!("{} {} ({})", h.service, h.version, h.status);
```

`health()` does not require authentication and is safe to call on a timer.

## API Endpoints

All authenticated endpoints require `Authorization: Bearer YOUR-API-KEY`.

| Method | Endpoint                     | Description                          |
|--------|------------------------------|--------------------------------------|
| GET    | `/health`                    | Health check (no auth)               |
| POST   | `/api/v1/init`               | Initialize / reload a context        |
| POST   | `/api/v1/modules/register`   | Register a proof checker module      |
| POST   | `/api/v1/verify`             | Check a cross-module call            |
| POST   | `/api/v1/theorems/register`  | Register a verified theorem          |
| POST   | `/api/v1/revoke`             | Revoke a module seed                 |
| GET    | `/api/v1/status?context_id=` | Current verified/scarred counts      |

## How It Works

Each module gets a unique seed-derived scope. Cross-module state access
isn't denied by a guard — it's structurally inexpressible. When a bug is
found, you revoke that module's seed. Only theorems whose lineage includes
that seed get scarred. Everything else stays clean.

## What This Solves

Proof checkers (Lean, Coq, Bend2, etc.) have a trust cascade problem:
one bug in any kernel module makes ALL verified theorems suspect.
DialectForge Verify contains the damage so one bug doesn't require
a full re-audit.

## Contact

info@dialectforge.com
https://dialectforge.com/verify

Patent Pending — App 63/990,122
© 2026 DialectForge. All rights reserved.
