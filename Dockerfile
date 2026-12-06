# The shape program, serving the review page and its endpoints (`shape serve`). See docs/docker.md.
FROM rust:1-slim-trixie AS build
# Root certificates this computer adds to HTTPS (an antivirus, a proxy): see docker/ca/README.md.
COPY docker/ca/ /usr/local/share/ca-certificates/extra/
RUN update-ca-certificates
WORKDIR /src
# The dependencies first, built against empty sources: this layer is kept until Cargo.lock changes.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs && touch src/lib.rs \
 && cargo build --release --locked && rm -rf src
COPY src ./src
# The page, its layout worker and the default tables are built into the program
# (src/service/page.rs, src/graph/tables.rs).
COPY mockups/review-app.html mockups/layout-worker.js ./mockups/
COPY data ./data
# Newer than the empty sources' build, so that cargo builds the real ones.
RUN touch src/main.rs src/lib.rs && cargo build --release --locked

FROM debian:trixie-slim
# What shape runs: git (and ssh for git@... sources) to fetch, curl to ask the platforms' APIs.
# Local clones mounted under /sources belong to another user than the one in the container, which
# git refuses unless told they are safe. The user keeps the uid 1000 of the image before, which
# the files of the existing volume belong to.
COPY docker/ca/ /usr/local/share/ca-certificates/extra/
RUN apt-get update \
 && apt-get install -y --no-install-recommends git openssh-client curl ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && update-ca-certificates \
 && git config --system --add safe.directory '/sources/*' \
 && groupadd --gid 1000 node \
 && useradd --uid 1000 --gid node --create-home --shell /bin/sh node \
 && install -d -o node -g node /home/shape
COPY --from=build /src/target/release/shape /usr/local/bin/shape
COPY --chmod=755 docker/entrypoint.sh /usr/local/bin/shape-entrypoint
USER node
WORKDIR /home/shape
# The database comes from SHAPE_DATABASE_URL, sign-in from the OIDC_... variables (docker-compose.yml).
ENV SHAPE_HOME=/home/shape SHAPE_BIND=0.0.0.0 SHAPE_PORT=8777
EXPOSE 8777
VOLUME /home/shape
ENTRYPOINT ["shape-entrypoint"]
CMD ["shape", "serve"]
