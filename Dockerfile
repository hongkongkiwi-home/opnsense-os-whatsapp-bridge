# syntax=docker/dockerfile:1

FROM rust:1.95-bookworm AS builder
WORKDIR /build
COPY daemon/Cargo.toml daemon/Cargo.lock ./
COPY daemon/src ./src
RUN cargo build --release --locked --bin whatsappbridge-daemon

FROM debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 --home-dir /var/lib/whatsapp-bridge --create-home whatsapp \
 && mkdir -p /var/lib/whatsapp-bridge && chown whatsapp:whatsapp /var/lib/whatsapp-bridge
COPY --from=builder /build/target/release/whatsappbridge-daemon /usr/local/bin/whatsappbridge-daemon
USER whatsapp
ENV WHATSAPP_LISTEN=0.0.0.0:9510 \
    WHATSAPP_DATA_DIR=/var/lib/whatsapp-bridge
EXPOSE 9510
VOLUME ["/var/lib/whatsapp-bridge"]
ENTRYPOINT ["whatsappbridge-daemon"]
