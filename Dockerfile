FROM node:22-bookworm-slim AS ui
WORKDIR /build
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY frontend/index.html frontend/tsconfig.json frontend/vite.config.ts ./
COPY frontend/src/ ./src/
COPY frontend/public/ ./public/
RUN npm run build

FROM rust:1.94.0-bookworm AS backend
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY backend/Cargo.toml ./backend/
COPY backend/src/ ./backend/src/
COPY examples/contracts/profiles.yaml ./examples/contracts/profiles.yaml
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/build/target cargo build --locked --release --package ariadne --bin ariadne && cp target/release/ariadne /build/ariadne

FROM python:3.13-slim-bookworm AS fixture
WORKDIR /app
COPY examples/jira/mock.py ./mock.py
RUN install -d -m 0700 -o 10001 -g 10001 /state
USER 10001:10001
ENV ARIADNE_MOCK_BIND=0.0.0.0
EXPOSE 8790
CMD ["python", "-B", "mock.py"]

FROM debian:bookworm-slim AS workspace
WORKDIR /app
RUN install -d -m 0700 -o 10001 -g 10001 /app/models
COPY --from=backend /build/ariadne /usr/local/bin/ariadne
COPY --from=ui /build/dist/ ./frontend/dist/
COPY examples/contracts/profiles.yaml ./examples/contracts/profiles.yaml
COPY examples/northstar/ ./examples/northstar/
USER 10001:10001
ENV ARIADNE_BIND=0.0.0.0:8787
EXPOSE 8787
ENTRYPOINT ["ariadne"]
CMD ["workspace"]

# Optional CPU review encoder. Only the two public adapter sources enter
# this stage. Model files are supplied as a read-only mount at runtime.
FROM python:3.13-slim-bookworm AS e5-runtime
WORKDIR /app
COPY ml/requirements.txt ./ml/requirements.txt
RUN python -m pip install --no-cache-dir --disable-pip-version-check --only-binary=:all: -r ml/requirements.txt
COPY ml/encoder.py ./ml/encoder.py
ENV ARIADNE_REVIEW_PYTHON=/usr/local/bin/python HF_HUB_OFFLINE=1 ORT_DISABLE_TELEMETRY=1
USER 10001:10001

FROM e5-runtime AS workspace-e5
COPY --from=workspace /usr/local/bin/ariadne /usr/local/bin/ariadne
COPY --from=workspace /app/ /app/
ENV ARIADNE_BIND=0.0.0.0:8787
EXPOSE 8787
ENTRYPOINT ["ariadne"]
CMD ["workspace"]

# Keep a plain docker build on the default Rust-only runtime.
FROM workspace AS default-workspace
