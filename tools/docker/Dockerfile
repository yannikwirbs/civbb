# The node as an image (ADR 0277), built by .github/workflows/image.yml. The context is the repository; .dockerignore says
# what of it goes in.

# The same Debian release in both stages: the program is linked against its C library.
FROM rust:1.100.0-slim-trixie AS build
# The toolchain this image has, so that rustup does not fetch the clippy and rustfmt of rust-toolchain.toml.
ENV RUSTUP_TOOLCHAIN=1.100.0
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p civbb-node && cargo xtask notices /licences
ARG COMMIT=unknown
# The node's licence promises its source to whoever uses it.
RUN echo "https://github.com/yannikwirbs/civbb/tree/$COMMIT" > /licences/SOURCE.txt

FROM debian:trixie-slim
ARG COMMIT=unknown
LABEL org.opencontainers.image.source="https://github.com/yannikwirbs/civbb" \
      org.opencontainers.image.revision="$COMMIT" \
      org.opencontainers.image.licenses="AGPL-3.0-only"
# Pelican mounts a server's files at /home/container; a named volume mounted there takes over this folder's owner.
RUN useradd --uid 1000 --create-home --home-dir /home/container container
COPY --from=build /src/target/release/civbb-node /usr/local/bin/
COPY --from=build /licences/ /usr/share/doc/civbb-node/
COPY --chmod=755 tools/docker/entrypoint.sh /usr/local/bin/entrypoint.sh
USER container
WORKDIR /home/container
EXPOSE 7777/udp
ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
