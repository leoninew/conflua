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

FROM python:3.12-slim

ENV PATH="/app/.venv/bin:$PATH" \
    PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1 \
    PYTHONUTF8=1 \
    CONFLUA_SERVER__HOST=0.0.0.0 \
    CONFLUA_SERVER__PORT=80 \
    CONFLUA_STATIC__DIRECTORY=./static

WORKDIR /app

COPY pyproject.toml uv.lock README.md ./
COPY src ./src
COPY config ./config
COPY alembic.ini ./alembic.ini
COPY migrations ./migrations

RUN python -m pip install --no-cache-dir --upgrade pip \
    && python -m pip install --no-cache-dir uv==0.12.5 \
    && uv sync --locked --no-dev --no-editable --extra postgres \
    && useradd --create-home --uid 10001 appuser \
    && install -d -o appuser -g appuser /app/logs /app/data

COPY --from=web-build /src/web/dist ./static

USER appuser
EXPOSE 80
CMD ["python", "-m", "conflua.server"]
