FROM rust:1-slim AS build
RUN apt-get update && apt-get install -y --no-install-recommends gcc libc6-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src src
# Only the server is built here, so leave the desktop app out of the workspace
RUN sed -i "/^\[workspace\]/,/^members/d" Cargo.toml
RUN cargo build --release

FROM debian:stable-slim
RUN useradd --system --uid 10001 wakit && mkdir /data && chown wakit /data
COPY --from=build /src/target/release/wakit-server /usr/local/bin/wakit-server
USER wakit
WORKDIR /data
VOLUME /data
ENV HOST=0.0.0.0
EXPOSE 3000
CMD ["wakit-server"]
