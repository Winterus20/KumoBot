FROM node:22-slim AS ui-builder
RUN corepack enable
WORKDIR /src/apps/kumo-ui
COPY apps/kumo-ui/package.json apps/kumo-ui/pnpm-lock.yaml* ./
RUN pnpm install --frozen-lockfile || pnpm install
COPY apps/kumo-ui/ ./
RUN pnpm build

FROM rust:1-bookworm AS rust-builder
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release --bin kumod --bin kumo

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --create-home --home-dir /var/lib/kumobot --shell /usr/sbin/nologin kumo

WORKDIR /app
COPY --from=rust-builder /src/target/release/kumod /usr/local/bin/kumod
COPY --from=rust-builder /src/target/release/kumo /usr/local/bin/kumo
COPY --from=ui-builder /src/apps/kumo-ui/dist /app/ui
COPY plugins /app/plugins

RUN mkdir -p /data && chown -R kumo:kumo /data /app
USER kumo

EXPOSE 8787
VOLUME ["/data"]

ENTRYPOINT ["/usr/local/bin/kumod"]
CMD ["--host", "0.0.0.0", "--port", "8787", "--data-dir", "/data", "--plugins-dir", "/app/plugins", "--ui-dist", "/app/ui"]
