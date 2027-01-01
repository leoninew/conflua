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

FROM node:22.23.4-alpine AS docs-build
WORKDIR /src/help
ENV COREPACK_ENABLE_DOWNLOAD_PROMPT=0
RUN npm install --global corepack@0.34.6

COPY help/package.json help/pnpm-lock.yaml ./
RUN --mount=type=cache,id=pnpm10-store,target=/pnpm/store,sharing=locked \
    corepack pnpm install --store-dir=/pnpm/store --frozen-lockfile

COPY help/ ./
RUN VITEPRESS_BASE=/docs/ corepack pnpm build

FROM node:22.23.4-alpine AS portal-build
WORKDIR /src
COPY portal/ ./portal/
COPY help/content/illustrations/ ./help/content/illustrations/
COPY web/public/conflua.png ./web/public/conflua.png
RUN node portal/scripts/build.mjs

FROM rust:1.90-slim-bookworm AS rust-build
WORKDIR /src

RUN apt-get update \
    && apt-get install --no-install-recommends -y pkg-config \
    && rm -rf /var/lib/apt/lists/*

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY desktop/Cargo.toml desktop/Cargo.toml

# Provide a stub binary for desktop workspace member resolution without compiling GUI deps.
RUN mkdir -p desktop/src \
    && printf 'fn main() {}\n' > desktop/src/main.rs \
    && cargo build --release -p conflua-gate --locked

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install --no-install-recommends -y ca-certificates tzdata \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --home-dir /var/lib/conflua-gate --uid 10001 --shell /usr/sbin/nologin gate \
    && install -d -o gate -g gate /var/lib/conflua-gate

WORKDIR /var/lib/conflua-gate
COPY --from=rust-build /src/target/release/conflua-gate /usr/local/bin/gate
COPY --from=web-build --chown=gate:gate /src/web/dist /srv/conflua/web/dist
COPY --from=portal-build --chown=gate:gate /src/portal/dist /srv/conflua/portal
COPY --from=docs-build --chown=gate:gate /src/help/.vitepress/dist /srv/conflua/docs

USER gate
EXPOSE 8443

ENTRYPOINT ["/usr/local/bin/gate"]
CMD ["serve", "--static-dir", "/srv/conflua/web/dist", "--portal-dir", "/srv/conflua/portal", "--docs-dir", "/srv/conflua/docs", "--db-file", "/var/lib/conflua-gate/gate.db", "--instances-file", "/var/lib/conflua-gate/instances.json"]
