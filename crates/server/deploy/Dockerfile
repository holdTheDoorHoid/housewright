# Build:  docker build -f crates/server/deploy/Dockerfile -t housewright-server .
# Run:    docker run -d -p 127.0.0.1:8787:8787 --ulimit nofile=65536:65536 \
#             -v hw-data:/data housewright-server
# HW_BEHIND_PROXY trusts X-Forwarded-For only from this container itself
# and from HW_TRUSTED_PROXY. A proxy on the host (the recipe above) or in
# another container reaches the server from Docker's own networks, which
# 172.16.0.0/12 covers by default. Publish the port only to 127.0.0.1 (or
# to the proxy's network), never to the LAN, or set HW_BEHIND_PROXY=false;
# if your Docker networks use other ranges, set HW_TRUSTED_PROXY to them.
FROM rust:1.92-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p housewright-server

FROM debian:bookworm-slim
RUN useradd --system --home /data housewright && mkdir /data && chown housewright /data
COPY --from=build /src/target/release/housewright-server /usr/local/bin/housewright-server
USER housewright
ENV HW_LISTEN=0.0.0.0:8787 HW_DATA_DIR=/data HW_BEHIND_PROXY=true HW_TRUSTED_PROXY=172.16.0.0/12
VOLUME /data
EXPOSE 8787
CMD ["housewright-server"]
