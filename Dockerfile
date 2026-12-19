FROM rust:1.85.1-bookworm@sha256:e51d0265072d2d9d5d320f6a44dde6b9ef13653b035098febd68cce8fa7c0bc4 AS rust-build
WORKDIR /src
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY .propr/cargo.sh .propr/cargo.sh
COPY crates crates
COPY migrations migrations
RUN bash .propr/cargo.sh build --release --locked -p labpilot-server

FROM node:22-bookworm@sha256:78986d44d38eda7b1824a770632130453fdaab178657be1f7e61b6de5d70f8ad AS frontend-build
WORKDIR /src
COPY frontend/package*.json ./
RUN npm ci --engine-strict
COPY frontend/ .
RUN npm run build

FROM debian:bookworm-slim@sha256:8fc23199a66929a35c183c2592c022cd5a99f07fd512fc0e1b9cee4b7329fe2c AS backend
RUN apt-get update && apt-get install -y --no-install-recommends curl ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=rust-build /src/target/release/labpilot-server /usr/local/bin/
USER 10001:10001
ENTRYPOINT ["/usr/local/bin/labpilot-server"]

FROM caddy:2-alpine@sha256:003a97808e781aa9f7e75cc2f43d34d461099031faf5e20faefb9f61126836f0 AS web
# De webserver luistert op 8081 en heeft geen bestands-capabilities nodig.
RUN if [ -n "$(getcap /usr/bin/caddy)" ]; then setcap -r /usr/bin/caddy; fi
COPY --from=frontend-build /src/build/ /srv/labpilot/
COPY deploy/Caddyfile /etc/caddy/Caddyfile
USER 10001:10001
