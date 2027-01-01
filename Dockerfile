# syntax=docker/dockerfile:1

FROM node:22.23.4-alpine AS web-build
WORKDIR /src/web
ENV COREPACK_ENABLE_DOWNLOAD_PROMPT=0
RUN npm install --global corepack@0.34.6

COPY web/package.json web/pnpm-lock.yaml web/pnpm-workspace.yaml web/.npmrc ./
RUN --mount=type=cache,id=pnpm10-store,target=/pnpm/store,sharing=locked \
    corepack pnpm install --store-dir=/pnpm/store --frozen-lockfile

COPY crates/conflua-protocol/fixtures/v1 /src/crates/conflua-protocol/fixtures/v1
COPY web/ ./
RUN corepack pnpm build

FROM rust:1.90-slim-bookworm AS rust-build
WORKDIR /src

RUN apt-get update \
    && apt-get install --no-install-recommends -y pkg-config \
    && rm -rf /var/lib/apt/lists/*

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY desktop/Cargo.toml desktop/Cargo.toml
COPY migrations ./migrations

# Provide a stub lib for desktop workspace member resolution without compiling GUI deps.
RUN mkdir -p desktop/src \
    && printf 'fn main() {}\n' > desktop/src/main.rs \
    && cargo build --release -p conflua-server --locked

FROM debian:bookworm-slim

ENV CONFLUA_SERVER__HOST=0.0.0.0 \
    CONFLUA_SERVER__PORT=80 \
    CONFLUA_STATIC__DIRECTORY=./static

WORKDIR /app

RUN apt-get update \
    && apt-get install --no-install-recommends -y ca-certificates git \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --uid 10001 appuser \
    && install -d -o appuser -g appuser /app/logs /app/data

COPY --from=rust-build /src/target/release/conflua-server /app/conflua-server
COPY config ./config
COPY --from=web-build /src/web/dist ./static

USER appuser
EXPOSE 80
CMD ["/app/conflua-server"]
