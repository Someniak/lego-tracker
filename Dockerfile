# ---- build ----
FROM rust:1.90-slim AS backend-build
WORKDIR /app/backend
COPY backend/ ./
RUN cargo build --release

FROM node:22-slim AS frontend-build
WORKDIR /app/frontend
COPY frontend/ ./
RUN npm ci && npm run build

# ---- runtime ----
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=backend-build /app/backend/target/release/lego-tracker /usr/local/bin/lego-tracker
COPY --from=frontend-build /app/frontend/dist /app/frontend/dist
RUN groupadd --gid 10001 app && useradd --uid 10001 --gid app --create-home app \
    && mkdir -p /data && chown -R app:app /app /data

ENV DATABASE_URL=sqlite:///data/lego.db \
    STATIC_DIR=/app/frontend/dist \
    BIND_ADDR=0.0.0.0:8000 \
    COOKIE_SECURE=true \
    RUST_LOG=info

USER app
EXPOSE 8000
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8000/api/healthz || exit 1
ENTRYPOINT ["lego-tracker"]
