# syntax=docker/dockerfile:1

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
COPY --chown=gate:gate web/dist /srv/conflua/web/dist

USER gate
EXPOSE 8443

ENTRYPOINT ["/usr/local/bin/gate"]
CMD ["serve", "--static-dir", "/srv/conflua/web/dist", "--instances-file", "/var/lib/conflua-gate/instances.json"]
