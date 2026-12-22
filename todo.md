# Production readiness plan

The app is functionally close to production readiness. The remaining work is
mostly shipping the open security/upgrade PR and closing operational and
defense-in-depth gaps.

Current status: PR #6 (`fix/security-hardening`) is open and mergeable, but CI
is pending. It includes the local 94-commit backlog plus the security fixes, so
verify the diff/CI before merging. GitHub still shows one moderate Dependabot
alert on the default branch until the fix lands.

## Phase 1 — Must-do before production

- [ ] **Merge PR #6 after CI is green**
  - Wait for the `lint and test` check to pass.
  - Confirm the moderate Dependabot alert clears after merge.
  - Remove the now-unused `RENOVATE_TOKEN` repository secret.
- [ ] **Publish the repository as public**
  - Keep `strix_runs/` gitignored and verify no secrets/local overrides are in
    history.
  - Use the hosted GitHub Renovate App; the self-hosted workflow is removed.
- [ ] **Terminate TLS in front of the app**
  - `docker-compose.prod.yml` publishes plain HTTP directly on `WEB_PORT`.
  - Put Caddy/nginx/Traefik or a tunnel in front of it; do not expose
    `WEB_PORT` directly to the internet.
  - Provide a fallback that self-generates a local self-signed CA and server
    certificate when no normal/ACME certificate is configured, with clear
    instructions for trusting and rotating it.
  - `COOKIE_SECURE=true` requires HTTPS; over HTTP login breaks and
    credentials/session cookies are exposed.
- [ ] **Fix and test production backups**
  - `docs/OPS.MD` documents `make server-backup`, but the Makefile has no such
    target (only the dev `db-backup`).
  - Add/fix the production backup target, copy snapshots off-host on a schedule,
    and perform a restore drill.
  - Backups contain saved provider secrets in `app_settings`; protect them.
- [ ] **Harden first-account bootstrap**
  - Replace `BOOTSTRAP_PASSWORD=change-me-to-something-long-and-random` in
    `prd.env`; the placeholder currently passes the length check.
  - Reject the example placeholder at startup or fail with a clear error.
  - Ensure the owner account exists before exposing the instance, otherwise the
    first visitor can register it.
- [ ] **Publish image delivery through GitHub**
  - CI does not build/publish an image, while prod compose pulls
    `ghcr.io/someniak/lego-tracker`.
  - Add a GitHub Actions release/workflow to build and publish the image to
    GHCR; make prod compose pull that GitHub-hosted image instead of building
    locally on the deploy host.
  - Set the GHCR package visibility/auth policy to match the now-public repo
    (public package for anonymous pulls, or registry credentials if private).
  - Update `docs/OPS.MD` to make GitHub Actions + GHCR the deploy path.
  - Remove or align the stale top-level `Dockerfile` (not `--locked`, no
    `sqlite3`); `docker/Dockerfile` is the canonical image.
- [ ] **Add production resource limits and logging guardrails**
  - Add the documented memory budget as `mem_limit` (128 MB target) in
    `docker-compose.prod.yml`.
  - Configure Docker log rotation/limits so container logs cannot grow
    unbounded.

## Phase 2 — Security and robustness hardening

- [ ] **Baseline HTTP security headers**
  - Add CSP with `frame-ancestors 'none'`, `X-Content-Type-Options: nosniff`,
    `Referrer-Policy`, `Cross-Origin-Opener-Policy`; add HSTS at the TLS proxy.
- [ ] **Protect side-effecting GET routes**
  - `GET /api/catalog/set/{n}?refresh=true` and image cache fills write cache
    rows and make outbound requests.
  - Require `POST` for refresh or add an Origin/CSRF check.
- [ ] **Cap image response sizes**
  - Image fetches currently use unbounded `read_to_end`; reject oversized or
    gzip-expanded responses before storing them.
- [ ] **Bound numeric and configuration inputs**
  - Cap copy quantity, monetary fields, piece counts and
    `brickset_public_gap_ms`.
  - Use checked/saturating arithmetic in aggregate calculations.
  - Reject or cap oversized secret values and control characters on settings
    input.
- [ ] **Align password policy and auth lifecycle**
  - Minimum length currently checks bytes while maximum checks characters;
    make both character-based.
  - Decide whether to document the lack of password reset or add a
    change-password path.
- [ ] **Fix documentation/configuration drift**
  - `prd.env.example` exposes `COOKIE_SAMESITE`, but the backend ignores it and
    hardcodes `SameSite::Lax`; remove the env entry or implement it.
  - Re-check the deleted-kit/sold-ledger wording in `AGENTS.md` against the
    implemented behavior and tests.
- [ ] **Add dependency vulnerability gate to CI**
  - Add `cargo deny check advisories` or `cargo audit` to CI so vulnerable
    lockfiles fail before merge.

## Phase 3 — Nice-to-have / ongoing operations

- [ ] **Monitoring and alerting**
  - Uptime check against `/api/healthz`, log aggregation, and an alert for
    container restarts/OOM/backup failures.
- [ ] **Strix SARIF tracking**
  - Optional scheduled/manual workflow uploading filtered `findings.sarif` to
    GitHub Code Scanning; keep raw `strix_runs/` local/gitignored.
- [ ] **Password change flow**
  - Add an authenticated password-change endpoint/UI if account recovery is
    expected.
- [ ] **Periodic restore and upgrade checks**
  - Test a restore from backup before upgrades; run migrations only after a
    fresh backup.

## Verification commands

- Backend tests: `cargo test --locked` (Rust 1.94)
- Backend lint: `cargo fmt --check && cargo clippy --all-targets --locked -- -D warnings`
- Frontend tests: `npm run test:unit`
- Frontend type check: `npm run check`
