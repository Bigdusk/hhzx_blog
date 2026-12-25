FROM node:24-alpine AS ui-builder
WORKDIR /ui
COPY ui/package.json ui/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY ui/ .
RUN npm run build-only

FROM rust:1.94-bookworm AS builder

WORKDIR /app
COPY api/Cargo.toml api/Cargo.lock ./
RUN mkdir -p src && printf 'fn main() {}\n' > src/main.rs && cargo fetch --locked

COPY api/ .
RUN cargo build --release --locked --bin hhzx_blog_api

FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates gosu \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home appuser \
    && mkdir -p /app/uploads /app/mta-runtime \
    && chown -R appuser:appuser /app

WORKDIR /app
COPY --from=builder /app/target/release/hhzx_blog_api /usr/local/bin/hhzx_blog_api
COPY --from=ui-builder /ui/dist/index.html /app/spa-index.html
COPY api/docker-entrypoint.sh /usr/local/bin/api-entrypoint
RUN chmod 755 /usr/local/bin/api-entrypoint

ENV HOST=0.0.0.0 \
    PORT=8888 \
    UPLOAD_DIR=/app/uploads \
    SPA_INDEX_FILE=/app/spa-index.html \
    RUST_LOG=hhzx_blog_api=info,tower_http=info

EXPOSE 8888 2525
ENTRYPOINT ["/usr/local/bin/api-entrypoint"]
