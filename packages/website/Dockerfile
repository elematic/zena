# Container image for the Zena documentation site.
#
# Packages the pre-built site (_site/), the compiled Zena HTTP server component
# (server.wasm), and the zena-run host binary into a minimal runtime image.
#
#   Build locally:          ./target/release/zena run ./packages/website:docker:build
#   Run locally:            ./target/release/zena run ./packages/website:docker:run
#   Deploy to Cloud Run:    ./target/release/zena run ./packages/website:deploy

FROM debian:trixie-slim

WORKDIR /app

COPY zena-run server.wasm ./
COPY _site ./_site

# Precompile server.wasm -> server.cwasm during the image build so container
# startup loads native code directly without invoking Cranelift.
RUN /app/zena-run --precompile /app/server.wasm

ENV HOST=0.0.0.0
ENV PORT=8080
EXPOSE 8080

USER www-data

CMD ["/app/zena-run", "--dir", "/app/_site::.", "/app/server.wasm"]
