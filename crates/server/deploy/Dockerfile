# Build:  docker build -f crates/server/deploy/Dockerfile -t housewright-server .
# Run:    docker run -d -p 127.0.0.1:8787:8787 --ulimit nofile=65536:65536 \
#             -v hw-data:/data housewright-server
# Behind a proxy, add -e HW_BEHIND_PROXY=true: the server then trusts
# X-Forwarded-For only from this container itself and from HW_TRUSTED_PROXY.
# A proxy on the host (the recipe in SELF-HOSTING.md) or in another
# container reaches the server from Docker's own networks, which
# 172.16.0.0/12 covers by default; if your Docker networks use other
# ranges, set HW_TRUSTED_PROXY to them. Off by default (security review of
# PR #33, A3): with the port published directly, nobody can choose their
# own address for the rate limits.
#
# Base images are pinned by digest (A2) and updated by Dependabot; the
# Rust version matches CI's.
FROM rust:1.100.0-bookworm@sha256:75d26c23c24cc6ea1cdabf0714a6bff8fd7bf3248716043fd7ae86dac7f41b94 AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p housewright-server

FROM debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e
RUN useradd --system --home /data housewright && mkdir /data && chown housewright /data
COPY --from=build /src/target/release/housewright-server /usr/local/bin/housewright-server
USER housewright
ENV HW_LISTEN=0.0.0.0:8787 HW_DATA_DIR=/data HW_BEHIND_PROXY=false HW_TRUSTED_PROXY=172.16.0.0/12
VOLUME /data
EXPOSE 8787
CMD ["housewright-server"]
