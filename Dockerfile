# syntax=docker/dockerfile:1
FROM rust:1.99.0-alpine AS build
RUN apk add --no-cache build-base
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY resources ./resources
COPY public ./public
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --locked --release && cp target/release/file-drop /file-drop
RUN install -d -o 1000 -g 1000 /runtime/inbox /runtime/state /runtime/tmp && \
    chmod 1777 /runtime/tmp

FROM scratch
COPY --from=build /file-drop /file-drop
COPY --from=build /runtime/ /
USER 1000:1000
ENV SERVER_HOST=0.0.0.0 \
    SERVER_PORT=3000 \
    FILE_DROP_ROOT=/inbox \
    FILE_DROP_CONFIG=/state/config.json \
    TMPDIR=/tmp
EXPOSE 3000
ENTRYPOINT ["/file-drop"]
