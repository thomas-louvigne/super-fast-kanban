FROM docker.io/library/rust:1-alpine AS build
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY . .
RUN cargo build --release --locked && mkdir /data

# The binary is static: nothing else is needed, not even a shell.
FROM scratch
COPY --from=build /src/target/release/super-fast-kanban /super-fast-kanban
COPY --from=build --chown=65532:65532 /data /data
USER 65532:65532
ENV FK_BIND=0.0.0.0:3000 FK_DATA_DIR=/data
VOLUME /data
EXPOSE 3000
ENTRYPOINT ["/super-fast-kanban"]
