# The shape program and the review page's server in one image. See docs/docker.md.
FROM rust:1-slim-trixie AS build
# Root certificates this computer adds to HTTPS (an antivirus, a proxy): see docker/ca/README.md.
COPY docker/ca/ /usr/local/share/ca-certificates/extra/
RUN update-ca-certificates
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
# The page is built into the program (src/service/page.rs).
COPY mockups/review-app.html ./mockups/
COPY mockups/layout-worker.js ./mockups/
RUN cargo build --release --locked

FROM node:24-trixie-slim
# git, ssh and curl are what `shape sync` runs. Local clones mounted under /sources belong to
# another user than the one in the container, which git refuses unless told they are safe.
COPY docker/ca/ /usr/local/share/ca-certificates/extra/
RUN apt-get update \
 && apt-get install -y --no-install-recommends git openssh-client curl ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && update-ca-certificates \
 && git config --system --add safe.directory '/sources/*' \
 && install -d -o node -g node /home/shape
# node and npm read the system's certificates, extra ones included.
ENV NODE_EXTRA_CA_CERTS=/etc/ssl/certs/ca-certificates.crt
WORKDIR /app
COPY mockups/package.json mockups/package-lock.json mockups/
RUN cd mockups && npm ci --omit=dev && npm cache clean --force
COPY data data
COPY mockups/serve.mjs mockups/auth.mjs mockups/build-layouts.mjs mockups/placed-layout.mjs mockups/graph-split.js mockups/review-app.html mockups/
COPY --from=build /src/target/release/shape /usr/local/bin/shape
COPY --chmod=755 docker/entrypoint.sh /usr/local/bin/shape-entrypoint
USER node
ENV SHAPE_HOME=/home/shape SHAPE_BIN=/usr/local/bin/shape SHAPE_BIND=0.0.0.0 SHAPE_PORT=8777 NODE_ENV=production
EXPOSE 8777
VOLUME /home/shape
ENTRYPOINT ["shape-entrypoint"]
CMD ["node", "mockups/serve.mjs"]
