# Build context: the repository root (see docker-compose.yml). Nothing to install on the host.
FROM rust:1-bookworm AS build
RUN rustup target add wasm32-unknown-unknown
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p wafl-reporting \
 && cargo build --release --locked -p wafl-parsers --target wasm32-unknown-unknown

FROM debian:bookworm-slim
LABEL org.opencontainers.image.source="https://github.com/wafelmolt/faf-WAFL_Reporting" \
      org.opencontainers.image.licenses="MIT"
COPY --from=build /src/target/release/wafl-reporting /app/wafl-reporting
COPY --from=build /src/target/wasm32-unknown-unknown/release/wafl_parsers.wasm /app/wafl_parsers.wasm
ENV WAFL_PARSERS_WASM=/app/wafl_parsers.wasm HOME=/tmp
ENTRYPOINT ["/app/wafl-reporting"]
CMD ["watch"]
