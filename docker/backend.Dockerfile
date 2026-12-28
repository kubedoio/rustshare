# =============================================================================
# Stage 1: Frontend Builder
# =============================================================================
ARG NODE_BUILDER_IMAGE=node:26-bookworm-slim@sha256:91800df00693b328158b9ed5ed77eb28d63afdba500fed37789eed57dc17e214
ARG RUST_BUILDER_IMAGE=rust:1.97.1-bookworm@sha256:0e2bcaef56d041a486784e54104a81aebe0da44bd03019bd70bc0401e42e4a97
FROM --platform=$BUILDPLATFORM ${NODE_BUILDER_IMAGE} AS frontend-builder

WORKDIR /app/frontend

ARG VITE_API_URL=/api/v1
ARG VITE_WS_URL=/api/ws
ENV VITE_API_URL=$VITE_API_URL
ENV VITE_WS_URL=$VITE_WS_URL

# Copy package files first for better layer caching
COPY frontend/package*.json ./

# Install dependencies (cached if package.json hasn't changed)
RUN npm ci --ignore-scripts

# Branding ARGs/ENVs live below the dependency install so changing them does
# not invalidate the npm cache layer; they are still set before the build.
ARG VITE_BRANDING_NAME=
ARG VITE_BRANDING_LOGO_URL=
ARG VITE_BRANDING_THEME=
ENV VITE_BRANDING_NAME="$VITE_BRANDING_NAME"
ENV VITE_BRANDING_LOGO_URL="$VITE_BRANDING_LOGO_URL"
ENV VITE_BRANDING_THEME="$VITE_BRANDING_THEME"

# Copy frontend source and build
COPY frontend ./
RUN npm run build

# =============================================================================
# Stage 2: Rust Builder
# We use a two-step approach without caching the target directory to ensure
# the binary is always built from the actual source code.
# =============================================================================
# Compiler pins are checked against rust-toolchain.toml by CI.
FROM ${RUST_BUILDER_IMAGE} AS builder

ARG TARGETPLATFORM
ARG USE_PRECOMPILED=false
ARG RUSTSHARE_SERVER_SHA256_AMD64
ARG RUSTSHARE_SERVER_SHA256_ARM64
WORKDIR /app

# Install build dependencies
RUN apt-get update && apt-get upgrade -y && apt-get install -y pkg-config libssl-dev \
    && rm -rf /var/lib/apt/lists/*

# Cache buster - change this to invalidate build cache
ARG CACHE_BUSTER=1

# Optional copy of precompiled binaries (glob pattern makes it optional)
COPY rustshare-server-x86_64-unknown-linux-gnu* ./
COPY rustshare-server-aarch64-unknown-linux-gnu* ./

# Copy all source code at once (no dummy file trick to avoid caching issues)
COPY Cargo.toml Cargo.lock ./
COPY rust-toolchain.toml ./
COPY backend ./backend/
COPY apps ./apps/
COPY crates ./crates/
COPY config/buzz-compatibility.env ./config/buzz-compatibility.env
COPY .sqlx ./.sqlx/

# Build the application or select precompiled binaries
ENV SQLX_OFFLINE=true
ENV CARGO_NET_RETRY=10
# Precompiled artifacts arrive via actions/download-artifact merge-multiple,
# which drops the exec bit; restore it so the runtime image can execute the
# binary. (strip preserves the file mode, so ordering vs. chmod is irrelevant.)
RUN mkdir -p target/release \
    && if [ "$USE_PRECOMPILED" = "true" ]; then \
        case "$TARGETPLATFORM" in \
            "linux/amd64") binary=rustshare-server-x86_64-unknown-linux-gnu; expected="$RUSTSHARE_SERVER_SHA256_AMD64" ;; \
            "linux/arm64") binary=rustshare-server-aarch64-unknown-linux-gnu; expected="$RUSTSHARE_SERVER_SHA256_ARM64" ;; \
            *) echo "Unsupported target platform for precompiled: $TARGETPLATFORM" >&2; exit 1 ;; \
        esac; \
        test -n "$expected" || { echo "Missing SHA-256 for precompiled binary on $TARGETPLATFORM" >&2; exit 1; }; \
        printf '%s  %s\n' "$expected" "$binary" | sha256sum --check --strict - || exit 1; \
        cp "$binary" target/release/rustshare-server; \
        chmod +x target/release/rustshare-server; \
    else \
        SWAGGER_UI_DOWNLOAD_URL=http://127.0.0.1:9/swagger-ui.zip cargo build --locked --release --bin rustshare-server; \
    fi \
    && strip target/release/rustshare-server

# The backend needs libgcc_s for Rust unwinding. Source it from the same
# official Debian 13 runtime family without inheriting cc's vulnerable zlib.
FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd AS runtime-libraries

# =============================================================================
# Stage 3: Runtime Image
# =============================================================================
FROM gcr.io/distroless/base-nossl-debian13:nonroot@sha256:a6d287ece9070d33e24682f426e24c95f3ee30ca5a5ffc0826d6be87aba0441b

# Copy binaries and frontend build
COPY --from=builder /app/target/release/rustshare-server /usr/local/bin/
COPY --from=runtime-libraries /lib/*-linux-gnu/libgcc_s.so.1 /usr/lib/
COPY --from=frontend-builder /app/frontend/build /app/frontend-build

ENV FRONTEND_DIST_DIR=/app/frontend-build

ARG VERSION=dev
ARG REVISION=unknown

LABEL org.opencontainers.image.title="RustShare Backend"
LABEL org.opencontainers.image.description="Self-hosted file sharing platform backend"
LABEL org.opencontainers.image.url="https://github.com/kubedoio/rustshare"
LABEL org.opencontainers.image.source="https://github.com/kubedoio/rustshare"
LABEL org.opencontainers.image.licenses="Apache-2.0"
LABEL org.opencontainers.image.version="${VERSION}"
LABEL org.opencontainers.image.revision="${REVISION}"

EXPOSE 8080

HEALTHCHECK --interval=30s --timeout=5s --start-period=5s --retries=3 \
    CMD ["/usr/local/bin/rustshare-server", "--healthcheck"]

CMD ["rustshare-server"]
