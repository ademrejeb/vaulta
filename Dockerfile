# syntax=docker/dockerfile:1.7
# Vaulta CLI image. Knowledge data is persisted under /data.
FROM rust:1-bookworm AS build
WORKDIR /src
RUN apt-get update \
    && apt-get install -y --no-install-recommends pkg-config libx11-dev libxcb1-dev libxkbcommon-dev libwayland-dev \
    && rm -rf /var/lib/apt/lists/*
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates ./crates
RUN cargo build --release --locked -p vaulta-cli

FROM debian:bookworm-slim AS runtime
ARG VERSION=0.1.1
ARG REVISION=unknown
LABEL org.opencontainers.image.title="Vaulta" \
      org.opencontainers.image.description="Your personal command knowledge base" \
      org.opencontainers.image.source="https://github.com/ademrejeb/vaulta" \
      org.opencontainers.image.version="${VERSION}" \
      org.opencontainers.image.revision="${REVISION}" \
      org.opencontainers.image.licenses="MIT"
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates libx11-6 libxcb1 libxkbcommon0 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --uid 10001 --shell /usr/sbin/nologin vaulta
COPY --from=build /src/target/release/vaulta /usr/local/bin/vaulta
ENV HOME=/home/vaulta \
    VAULTA_HOME=/data \
    XDG_DATA_HOME=/data \
    XDG_CONFIG_HOME=/data \
    XDG_CACHE_HOME=/data/cache
RUN mkdir -p /data /home/vaulta \
    && chown -R vaulta:vaulta /data /home/vaulta
USER vaulta
VOLUME ["/data"]
WORKDIR /data
ENTRYPOINT ["vaulta"]
CMD ["--help"]
