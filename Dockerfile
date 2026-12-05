FROM docker.io/library/rust:1-alpine AS builder
WORKDIR /app
COPY . .
RUN cargo build --locked --release --no-default-features --features mcp

FROM docker.io/library/alpine:3.21
COPY --from=builder /app/target/release/mcpspy /usr/local/bin/mcpspy
RUN adduser -D -H -u 10001 mcp && mkdir -p /data /workspace && chown mcp:mcp /data /workspace
USER mcp
WORKDIR /workspace
ENV XDG_DATA_HOME=/data HOME=/data
CMD ["mcpspy", "mcp"]