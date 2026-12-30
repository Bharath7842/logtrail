# One image: the screens (static Next.js) and the Rust server.
# The screens are the same on every processor, so they are built once on the build machine.
FROM --platform=$BUILDPLATFORM node:22-bookworm-slim AS screens
WORKDIR /app
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci
COPY frontend/ ./
RUN NEXT_TELEMETRY_DISABLED=1 npm run build

# Cross-compiled for arm64 (Apple Silicon); emulating the whole compile would take far longer.
FROM --platform=$BUILDPLATFORM rust:1-bookworm AS server
ARG TARGETARCH
ARG BUILDARCH
WORKDIR /app
COPY backend/Cargo.toml backend/Cargo.lock ./
COPY backend/src ./src
RUN set -e; \
    if [ "$TARGETARCH" = "$BUILDARCH" ]; then cargo build --release --locked; cp target/release/logtrail /logtrail; \
    else \
      case "$TARGETARCH" in arm64) triple=aarch64-unknown-linux-gnu; gnu=aarch64-linux-gnu ;; amd64) triple=x86_64-unknown-linux-gnu; gnu=x86-64-linux-gnu ;; *) echo "unsupported $TARGETARCH"; exit 1 ;; esac; \
      apt-get update; apt-get install -y --no-install-recommends "gcc-$gnu" "g++-$gnu" "libc6-dev-$TARGETARCH-cross" cmake; \
      rustup target add "$triple"; \
      cc=$(echo "$gnu" | tr - _ | sed 's/x86_64_linux_gnu/x86_64-linux-gnu/; s/aarch64_linux_gnu/aarch64-linux-gnu/')-gcc; \
      var=$(echo "$triple" | tr 'a-z-' 'A-Z_'); \
      env "CARGO_TARGET_${var}_LINKER=$cc" "CC_$(echo "$triple" | tr - _)=$cc" cargo build --release --locked --target "$triple"; \
      cp "target/$triple/release/logtrail" /logtrail; \
    fi

# The claude program, for Ask AI. Checked against the checksum Anthropic publishes for the release.
FROM --platform=$BUILDPLATFORM debian:bookworm-slim AS claude
ARG TARGETARCH
ARG CLAUDE_VERSION=2.1.345
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl jq
RUN set -e; \
    case "$TARGETARCH" in arm64) platform=linux-arm64 ;; amd64) platform=linux-x64 ;; *) echo "unsupported $TARGETARCH"; exit 1 ;; esac; \
    base="https://downloads.claude.ai/claude-code-releases/$CLAUDE_VERSION"; \
    curl -fsSL -o /claude "$base/$platform/claude"; \
    sum=$(curl -fsSL "$base/manifest.json" | jq -er ".platforms[\"$platform\"].checksum"); \
    echo "$sum  /claude" | sha256sum -c -; \
    chmod 755 /claude

FROM debian:bookworm-slim
# ssh is only used to read log files on other servers.
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates openssh-client curl \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --uid 10001 --create-home logtrail && mkdir /data && chown logtrail /data
COPY --from=server /logtrail /usr/local/bin/logtrail
COPY --from=claude /claude /usr/local/bin/claude
COPY --from=screens /app/out /app/web
USER logtrail
ENV BIND=0.0.0.0:8080 DATA_DIR=/data STATIC_DIR=/app/web KUBE_LOCALHOST_ALIAS=kubernetes.docker.internal
VOLUME /data
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s CMD curl -s -o /dev/null http://127.0.0.1:8080/ || exit 1
ENTRYPOINT ["logtrail"]
