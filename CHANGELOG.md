# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.0] - 2026-04-16

Initial public release.

### Added
- `DFVerifyClient::new(api_key)` with default base URL `https://verify.dialectforge.com`
- `.with_base_url(url)` for on-prem / staging deployments
- Stable `context_id` derivation: `"ctx_" + first 8 bytes of SHA-256("dfverify-v0.2-ctx:" || api_key)`.
  The context id is identical across client restarts and server restarts, so your
  verification context and its dependency graph survive both.
- `InitResult.reloaded` flag — true when the server recovered your context from
  disk, false when it was freshly created. Lets you log context lifecycle events.
- Typed `DFVError` enum with variants for `DialectFault`, `TerminalFault`,
  `RevokedFault`, `Api { status, message }`, `Transport`, `NotInitialized`, and
  `BadResponse`. Replaces the stringly-typed errors from the pre-release prototype.
- `health()` method for unauthenticated liveness checks.
- `register_observer(id)` for observe-bond modules (e.g. LLM tactic generators)
  that can read but not write. Cross-module writes from observers raise
  `TerminalFault`.
- `status()` returns `(verified, scarred, transitively_scarred)` counts.
- `stable_context_id()` method so you can inspect the derived context id before
  calling `init()`.

### Security
- SDK is Apache-2.0 licensed; no patent grant. The patented isolation primitive
  lives server-side; the SDK is a thin HTTP wrapper. Using the service requires
  a commercial agreement with DialectForge.

## Prior history

Pre-0.2 versions were internal prototypes distributed by zip to a small group of
evaluators and are not documented here. They required explicit `base_url` passing
and used untyped `String` errors.

[0.2.0]: https://github.com/dialectforge/dialectforge-verify/releases/tag/v0.2.0
