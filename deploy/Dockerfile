# syntax=docker/dockerfile:1
#
# KumoBot image: kumod + kumo CLI (native) and the Rune wasm web UI.
# The web UI is baked into /app/ui and served by kumod via KUMO_UI_DIR.
# The wasm stage mirrors scripts/web-build.ps1 (release build): wasm32
# target -> cargo build -> wasm-bindgen (Cargo.lock-pinned) -> Inter
# faces + index.html/manifest/icons from scripts/web-assets/.
# NOTE: scripts/web-assets/index.html and manifest.webmanifest are kept
# in sync with the copies web-build.ps1 generates inline.

FROM rust:1-bookworm AS web-builder
WORKDIR /src
COPY . .
RUN rustup target add wasm32-unknown-unknown
# wasm-bindgen CLI must match Cargo.lock exactly (same rule as
# web-build.ps1). The version is pinned by ARG + sha256 of the upstream
# musl tarball; the build fails loudly when Cargo.lock moves on --
# bump both values together.
ARG WASM_BINDGEN_VERSION=0.2.130
ARG WASM_BINDGEN_SHA256=9687f3bb551b9f66f37ed32a40d7913a00f7962db653054e56857bc306c3227f
RUN set -eu; \
    LOCKED="$(awk '/^name = "wasm-bindgen"$/{getline; gsub(/"/, "", $3); print $3; exit}' Cargo.lock)"; \
    if [ "$LOCKED" != "$WASM_BINDGEN_VERSION" ]; then \
      echo "Cargo.lock pins wasm-bindgen $LOCKED, Dockerfile ARG is $WASM_BINDGEN_VERSION -- bump WASM_BINDGEN_VERSION and WASM_BINDGEN_SHA256" >&2; exit 1; \
    fi; \
    curl -fsSL -o /tmp/wasm-bindgen.tar.gz "https://github.com/wasm-bindgen/wasm-bindgen/releases/download/$WASM_BINDGEN_VERSION/wasm-bindgen-$WASM_BINDGEN_VERSION-x86_64-unknown-linux-musl.tar.gz"; \
    echo "$WASM_BINDGEN_SHA256  /tmp/wasm-bindgen.tar.gz" | sha256sum -c -; \
    tar -xzf /tmp/wasm-bindgen.tar.gz -C /tmp; \
    install -m 0755 "/tmp/wasm-bindgen-$WASM_BINDGEN_VERSION-x86_64-unknown-linux-musl/wasm-bindgen" /usr/local/bin/wasm-bindgen
RUN cargo build --release -p kumo-rune --target wasm32-unknown-unknown
RUN set -eu; \
    mkdir -p /web; \
    wasm-bindgen --target web --out-dir /web target/wasm32-unknown-unknown/release/kumo_rune.wasm; \
    cp scripts/web-assets/index.html scripts/web-assets/manifest.webmanifest \
       scripts/web-assets/icon.svg scripts/web-assets/favicon.ico \
       scripts/web-assets/icon-192.png scripts/web-assets/icon-512.png \
       scripts/web-assets/apple-touch-icon.png /web/; \
    find "${CARGO_HOME:-$HOME/.cargo}/git/checkouts" -path '*/assets/web/Inter-*.ttf' -exec cp {} /web/ \; || true; \
    ls -la /web

FROM rust:1-bookworm AS rust-builder
WORKDIR /src
COPY . .
RUN cargo build --release --bin kumod --bin kumo

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --create-home --home-dir /var/lib/kumobot --shell /usr/sbin/nologin kumo

WORKDIR /app
COPY --from=rust-builder /src/target/release/kumod /usr/local/bin/kumod
COPY --from=rust-builder /src/target/release/kumo /usr/local/bin/kumo
COPY --from=web-builder /web /app/ui
COPY plugins /app/plugins
ENV KUMO_UI_DIR=/app/ui

RUN mkdir -p /data && chown -R kumo:kumo /data /app
USER kumo

EXPOSE 8787
VOLUME ["/data"]

ENTRYPOINT ["/usr/local/bin/kumod"]
CMD ["--host", "0.0.0.0", "--port", "8787", "--data-dir", "/data", "--plugins-dir", "/app/plugins"]
