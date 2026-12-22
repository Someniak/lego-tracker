# syntax=docker/dockerfile:1

# Base images are parameterised so a CI mirror can route them; the defaults are
# the public images, which is what a local build uses unchanged.
ARG RUST_IMAGE=rust:1.94-slim
ARG NODE_IMAGE=node:22-slim
ARG DEBIAN_IMAGE=debian:bookworm-slim

# ---- stage 1: build the Svelte SPA ----
# Split into deps / source / build so the dev compose can target `frontend-src`
# (node_modules + source, no prod build) and hot-reload against it.
FROM ${NODE_IMAGE} AS frontend-deps
WORKDIR /app/frontend
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci

FROM frontend-deps AS frontend-src
COPY frontend/ ./

FROM frontend-src AS frontend
RUN npm run build   # -> /app/frontend/dist

# ---- stage 2: compile the Rust backend ----
# Dependencies are built in their own layer, keyed only on Cargo.toml/Cargo.lock,
# so editing a .rs file does not recompile the world.
FROM ${RUST_IMAGE} AS backend-deps
WORKDIR /app/backend
# sqlx's `migrate!` macro needs the migrations directory to exist at compile
# time, even in this dependency-only stage.
COPY backend/Cargo.toml backend/Cargo.lock* ./
RUN mkdir -p src migrations \
    && echo "fn main() {}" > src/main.rs \
    && echo "" > src/lib.rs \
    && cargo build --release --locked \
    && rm -rf src target/release/deps/lego_tracker* target/release/lego-tracker*

FROM backend-deps AS backend
# sqlite3 backs the dev database targets (`make db-shell`, `make db-backup`),
# which exec into this stage. Install it before the source copy so it stays
# cached when backend/ changes.
RUN apt-get update \
    && apt-get install -y --no-install-recommends sqlite3 \
    && rm -rf /var/lib/apt/lists/*
COPY backend/ ./
# Touch main.rs so cargo relinks our binary rather than reusing the stub above.
RUN touch src/main.rs src/lib.rs && cargo build --release --locked

# ---- stage 3: the runtime image ----
# One container: the binary serves the built SPA from the same origin, which is
# why there is no CORS and no reverse proxy in front of the API.
FROM ${DEBIAN_IMAGE} AS runtime

# ca-certificates for outbound TLS (there is none today, but the image should not
# be a trap the day one is added); curl backs the healthcheck; sqlite3 backs the
# documented `.backup` commands in docs/OPS.MD.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl sqlite3 \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY --from=backend /app/backend/target/release/lego-tracker /usr/local/bin/lego-tracker
COPY --from=frontend /app/frontend/dist /app/frontend/dist

# The database lives on a volume, so the directory has to exist and be writable
# by the unprivileged user before the volume is mounted over it.
RUN groupadd --gid 10001 app \
    && useradd --uid 10001 --gid app --create-home app \
    && mkdir -p /data && chown -R app:app /app /data

ENV DATABASE_URL=sqlite:///data/lego.db \
    STATIC_DIR=/app/frontend/dist \
    BIND_ADDR=0.0.0.0:8000 \
    COOKIE_SECURE=true \
    RUST_LOG=info

USER app
EXPOSE 8000

# start-period covers opening the database and running migrations before the
# first request is answered; failures during it do not count against retries.
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8000/api/healthz || exit 1

ENTRYPOINT ["lego-tracker"]
