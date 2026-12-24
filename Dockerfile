# One image: the screens (static Next.js) and the Rust server.
FROM node:22-bookworm-slim AS screens
WORKDIR /app
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci
COPY frontend/ ./
RUN NEXT_TELEMETRY_DISABLED=1 npm run build

FROM rust:1-bookworm AS server
WORKDIR /app
COPY backend/Cargo.toml backend/Cargo.lock ./
COPY backend/src ./src
RUN cargo build --release --locked

FROM debian:bookworm-slim
# ssh is only used to read log files on other servers.
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates openssh-client curl \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --uid 10001 --create-home logtrail && mkdir /data && chown logtrail /data
COPY --from=server /app/target/release/logtrail /usr/local/bin/logtrail
COPY --from=screens /app/out /app/web
USER logtrail
ENV BIND=0.0.0.0:8080 DATA_DIR=/data STATIC_DIR=/app/web KUBE_LOCALHOST_ALIAS=kubernetes.docker.internal
VOLUME /data
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s CMD curl -s -o /dev/null http://127.0.0.1:8080/ || exit 1
ENTRYPOINT ["logtrail"]
