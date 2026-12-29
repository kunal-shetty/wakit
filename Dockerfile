FROM rust:1-slim AS build
RUN apt-get update && apt-get install -y --no-install-recommends gcc libc6-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src src
RUN cargo build --release --locked

FROM debian:stable-slim
RUN useradd --system --uid 10001 wakit && mkdir /data && chown wakit /data
COPY --from=build /src/target/release/wakit /usr/local/bin/wakit
USER wakit
WORKDIR /data
VOLUME /data
ENV HOST=0.0.0.0
EXPOSE 3000
CMD ["wakit"]
