# Maintenance shortcuts for the LEGO tracker.
#   make            -> list available targets
#   make dev        -> hot-reloading dev stack:
#                      http://localhost:8000 (app)  http://localhost:8080 (api)
#   make prod-up    -> pull the GHCR image and run the production stack (TLS on WEB_PORT)
#
# Backend targets (migrate, shell, …) run inside the dev `backend` container, so
# start `make dev-up` first.

# Docker sources live under docker/. `--project-directory .` keeps every relative
# path in those compose files anchored to the repo root.
DEV   := docker/docker-compose.dev.yml
BUILD := docker/docker-compose.build.yml
PROD  := docker/docker-compose.prod.yml
DC    := docker compose --project-directory .
# PID of the background file-sync watcher, so dev-up/dev-down can manage it.
DEV_WATCH_PID := .dev-watch.pid

# Local toolchains. Everything is Docker by default; these targets exist so the
# same suites can run on a host that has rustup + node installed (and so CI does
# not need the daemon).
CARGO ?= cargo
NPM   ?= npm

.DEFAULT_GOAL := help

.PHONY: help
help: ## Show this help
	@grep -hE '^[a-zA-Z0-9_-]+:.*?## ' $(MAKEFILE_LIST) \
		| sort \
		| awk 'BEGIN{FS=":.*?## "}{printf "  \033[36m%-18s\033[0m %s\n", $$1, $$2}'

# ----- dev (hot reload) -----------------------------------------------------
.PHONY: dev
dev: ## Start the dev stack in the foreground with file-sync hot reload
	$(DC) -f $(DEV) up --build --watch

.PHONY: dev-up
dev-up: ## Start the dev stack in the background with file-sync hot reload
	$(DC) -f $(DEV) up -d --build
	@$(MAKE) --no-print-directory dev-watch

# `up -d` cannot take --watch (compose rejects the combination), so the sync that
# makes both servers reload on save is a separate background process. Without it
# a detached stack serves the code baked into the image and edits do nothing.
.PHONY: dev-watch
dev-watch: ## (Re)start the background file-sync watcher for a detached dev stack
	@if [ -f $(DEV_WATCH_PID) ] && kill -0 "$$(cat $(DEV_WATCH_PID))" 2>/dev/null; then \
		echo "file-sync watcher already running (pid $$(cat $(DEV_WATCH_PID)))"; \
	else \
		rm -f $(DEV_WATCH_PID); \
		nohup $(DC) -f $(DEV) watch --no-up >/dev/null 2>&1 & \
		echo $$! > $(DEV_WATCH_PID); \
		echo "file-sync watcher started (pid $$(cat $(DEV_WATCH_PID)))"; \
	fi

.PHONY: dev-watch-stop
dev-watch-stop: ## Stop the background file-sync watcher
	@if [ -f $(DEV_WATCH_PID) ]; then \
		pid=$$(cat $(DEV_WATCH_PID)); \
		kill "$$pid" 2>/dev/null || true; \
		pkill -P "$$pid" 2>/dev/null || true; \
		rm -f $(DEV_WATCH_PID); \
		echo "file-sync watcher stopped"; \
	fi

.PHONY: dev-down
dev-down: dev-watch-stop ## Stop and remove the dev stack
	$(DC) -f $(DEV) down --remove-orphans

.PHONY: dev-logs
dev-logs: ## Tail dev stack logs
	$(DC) -f $(DEV) logs -f

.PHONY: dev-restart
dev-restart: dev-down dev-up ## Restart the dev stack

.PHONY: dev-url
dev-url: ## Print the dev app URL
	@echo "http://localhost:8000"

# ----- prod (combined image) ------------------------------------------------
.PHONY: build-image
build-image: ## Build the production image locally as :dev (not the deploy path)
	IMAGE_TAG=dev $(DC) -f $(BUILD) build

.PHONY: pull-image
pull-image: ## Pull the published GitHub-hosted production image (+ Caddy)
	$(DC) --env-file prd.env -f $(PROD) pull

.PHONY: prod-up
prod-up: pull-image ## Pull the GHCR image and start the production stack (TLS via Caddy)
	$(DC) --env-file prd.env -f $(PROD) up -d

.PHONY: prod-up-local
prod-up-local: build-image ## Build :dev locally then run the prod stack (local verification only)
	IMAGE_TAG=dev $(DC) --env-file prd.env -f $(PROD) up -d

.PHONY: prod-down
prod-down: ## Stop and remove the prod stack (keeps the data volumes)
	$(DC) --env-file prd.env -f $(PROD) down --remove-orphans

.PHONY: prod-logs
prod-logs: ## Tail prod stack logs
	$(DC) --env-file prd.env -f $(PROD) logs -f

# ----- local toolchain (no Docker) ------------------------------------------
.PHONY: run-backend
run-backend: ## Run the API locally with cargo (http://localhost:8080)
	@set -a; if [ -f dev.env ]; then . ./dev.env; fi; set +a; \
	cd backend && DATABASE_URL="$${DATABASE_URL:-sqlite://data/lego.db}" BIND_ADDR="$${BIND_ADDR:-0.0.0.0:8080}" $(CARGO) run

.PHONY: run-frontend
run-frontend: ## Run the Vite dev server locally (http://localhost:8000)
	cd frontend && $(NPM) run dev

.PHONY: build
build: ## Build the SPA and the release binary locally
	cd frontend && $(NPM) ci && $(NPM) run build
	cd backend && $(CARGO) build --release --locked

# ----- database -------------------------------------------------------------
.PHONY: db-shell
db-shell: ## Open a sqlite3 shell on the dev database
	$(DC) -f $(DEV) exec backend sh -c 'sqlite3 /data/lego.db'

.PHONY: db-backup
db-backup: ## Snapshot the dev database into ./backups (safe while running: uses sqlite3 .backup)
	@mkdir -p backups
	$(DC) -f $(DEV) exec -T backend sh -c 'sqlite3 /data/lego.db ".backup /tmp/snapshot.db"' \
		&& $(DC) -f $(DEV) cp backend:/tmp/snapshot.db "backups/lego-$$(date +%Y%m%d-%H%M%S).db" \
		&& echo "backup written to backups/"
	@ls -1t backups | head -5

.PHONY: server-backup
server-backup: ## Snapshot the prod database into ./backups (safe while running: uses sqlite3 .backup)
	@mkdir -p backups
	@stamp=$$(date +%Y%m%d-%H%M%S); \
	$(DC) --env-file prd.env -f $(PROD) exec -T web sh -c 'rm -f /tmp/snapshot.db && sqlite3 /data/lego.db ".backup /tmp/snapshot.db"' \
		&& $(DC) --env-file prd.env -f $(PROD) cp web:/tmp/snapshot.db "backups/lego-$$stamp.db" \
		&& $(DC) --env-file prd.env -f $(PROD) exec -T web rm -f /tmp/snapshot.db \
		&& chmod 600 "backups/lego-$$stamp.db" \
		&& echo "backup written to backups/lego-$$stamp.db"
	@ls -1t backups | head -5

.PHONY: server-restore
server-restore: ## Restore prod database from BACKUP=backups/<file> (destructive; stops web first)
	@test -n "$(BACKUP)" || { echo "usage: make server-restore BACKUP=backups/lego-<timestamp>.db" >&2; exit 1; }
	@test -f "$(BACKUP)" || { echo "backup not found: $(BACKUP)" >&2; exit 1; }
	@case "$(abspath $(BACKUP))" in "$$(pwd)/backups/"*) ;; *) echo "BACKUP must live under backups/ so it can be mounted" >&2; exit 1;; esac
	$(DC) --env-file prd.env -f $(PROD) stop web
	docker run --rm -v lego-tracker-data:/data -v "$$(pwd)/backups:/backups:ro" debian:bookworm-slim sh -c 'set -eu; rm -f /data/lego.db*; cp "/backups/$(notdir $(BACKUP))" /data/lego.db; chown 10001:10001 /data/lego.db'
	$(DC) --env-file prd.env -f $(PROD) up -d web
	@echo "restored $(BACKUP); prod stack is up"

.PHONY: shell
shell: ## Open a shell in the dev backend container
	$(DC) -f $(DEV) exec backend sh

# ----- tests ----------------------------------------------------------------
.PHONY: test
test: test-backend test-frontend ## Run the backend + frontend suites

.PHONY: test-backend
test-backend: ## Run the Rust unit + integration tests
	cd backend && $(CARGO) test --locked

.PHONY: test-frontend
test-frontend: ## Run svelte-check (0 warnings required) + Vitest units
	cd frontend && $(NPM) run check && $(NPM) run test:unit

.PHONY: diagrams
diagrams: ## Render docs/arch Mermaid sources to docs/arch/exports SVGs
	./scripts/render-diagrams.sh

.PHONY: diagrams-check
diagrams-check: ## Fail if committed Mermaid SVGs are stale
	./scripts/render-diagrams.sh --check

.PHONY: fmt
fmt: ## Format the Rust sources
	cd backend && $(CARGO) fmt

.PHONY: lint
lint: ## Check Rust formatting and lint with clippy (warnings are errors)
	cd backend && $(CARGO) fmt --check && $(CARGO) clippy --all-targets --locked -- -D warnings

# ----- housekeeping ---------------------------------------------------------
.PHONY: ps
ps: ## Show this project's containers
	$(DC) -f $(DEV) ps

.PHONY: clean
clean: ## Stop everything AND delete data volumes (DESTRUCTIVE: wipes the database)
	-$(DC) -f $(DEV) down -v --remove-orphans
	-$(DC) --env-file prd.env -f $(PROD) down -v --remove-orphans
