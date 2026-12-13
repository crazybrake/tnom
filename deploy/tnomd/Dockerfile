# tnomd in a container, built from this repository. The build context is
# the repository root: docker compose -f deploy/tor/compose.yaml build.
# See docs/tor-server.md.
ARG RUST_DIGEST=9181b56c2a21ab1d5e73cffe04fc762426d30aa7fac3c91141dd033f49a7fc8b
ARG DEBIAN_DIGEST=e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e

FROM rust:1.99.1-bookworm@sha256:${RUST_DIGEST} AS build
RUN apt-get update && apt-get install -y --no-install-recommends \
    pkg-config && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY . .
RUN cargo build --locked --release -p im-server --bin tnomd

FROM debian:bookworm-slim@sha256:${DEBIAN_DIGEST}
# One user with no login; the profile lives in the volume /data.
RUN useradd --system --uid 10001 --home-dir /data --shell /usr/sbin/nologin \
        tnomd \
    && install -d -o tnomd -g tnomd -m 0700 /data
COPY --from=build /src/target/release/tnomd /usr/local/bin/tnomd
USER tnomd
VOLUME /data
CMD ["tnomd", "-p", "/data/server", "--listen", "0.0.0.0:7443"]
