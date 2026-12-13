# syntax=docker/dockerfile:1

FROM node:22.23.4-alpine AS web-build
WORKDIR /src/web
ENV COREPACK_ENABLE_DOWNLOAD_PROMPT=0
RUN npm install --global corepack@0.34.6

COPY web/package.json web/pnpm-lock.yaml web/pnpm-workspace.yaml web/.npmrc ./
RUN --mount=type=cache,id=pnpm10-store,target=/pnpm/store,sharing=locked \
    corepack pnpm install --store-dir=/pnpm/store --frozen-lockfile

COPY gate/protocol/v1/fixtures /src/gate/protocol/v1/fixtures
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

FROM golang:1.25-alpine AS builder
WORKDIR /src/gate

COPY gate/go.mod gate/go.sum ./
RUN go mod download

COPY gate/ ./
RUN CGO_ENABLED=0 GOOS=linux go build -trimpath -ldflags="-s -w" -o /out/gate ./cmd/gate

FROM alpine:3.21 AS runtime
RUN apk add --no-cache ca-certificates tzdata \
  && adduser -D -u 10001 -h /var/lib/conflua-gate gate

WORKDIR /var/lib/conflua-gate
COPY --from=builder /out/gate /usr/local/bin/gate
COPY --from=web-build --chown=gate:gate /src/web/dist /srv/conflua/web/dist
COPY --from=portal-build --chown=gate:gate /src/portal/dist /srv/conflua/portal
COPY --from=docs-build --chown=gate:gate /src/help/.vitepress/dist /srv/conflua/docs

USER gate
EXPOSE 8443

ENTRYPOINT ["/usr/local/bin/gate"]
CMD ["serve", "--static-dir", "/srv/conflua/web/dist", "--portal-dir", "/srv/conflua/portal", "--docs-dir", "/srv/conflua/docs", "--instances-file", "/var/lib/conflua-gate/instances.json"]
