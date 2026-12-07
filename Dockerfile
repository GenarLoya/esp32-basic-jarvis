# Jarvis agent: web console + board link + rhythm patterns + tools.
# Build context = repo root (the agent uses ../protocol and ../anim).
FROM rust:1-bookworm AS build
WORKDIR /src
COPY protocol protocol
COPY anim anim
COPY agent/Cargo.toml agent/Cargo.lock agent/
COPY agent/src agent/src
RUN cd agent && cargo build --release --locked

FROM debian:bookworm-slim
RUN useradd --system --uid 10001 --home-dir /data jarvis \
 && mkdir -p /data /app && chown jarvis /data
COPY --from=build /src/agent/target/release/jarvis-agent /usr/local/bin/jarvis-agent
COPY agent/web /app/web
ENV JARVIS_LISTEN=0.0.0.0:8090 \
    JARVIS_WEB=/app/web/index.html \
    JARVIS_PATTERNS=/data/patterns.json
USER jarvis
VOLUME /data
EXPOSE 8090
CMD ["jarvis-agent"]
