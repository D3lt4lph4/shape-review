# The development image: build and test the project in a container. See docs/docker.md.
FROM node:24-trixie-slim AS node

FROM rust:1-slim-trixie
# Root certificates this computer adds to HTTPS (an antivirus, a proxy): see docker/ca/README.md.
COPY docker/ca/ /usr/local/share/ca-certificates/extra/
RUN apt-get update \
 && apt-get install -y --no-install-recommends git openssh-client curl ca-certificates python3 postgresql-client \
 && rm -rf /var/lib/apt/lists/* \
 && update-ca-certificates \
 && rustup component add rustfmt clippy
# node and npm from the official image, the same major version as the runtime image (Dockerfile).
COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules /usr/local/lib/node_modules
RUN ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \
 && ln -s ../lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx
# node, npm and cargo read the system's certificates, extra ones included.
ENV NODE_EXTRA_CA_CERTS=/etc/ssl/certs/ca-certificates.crt
# The source is a bind mount owned by another user, which git refuses unless told it is safe.
RUN git config --system --add safe.directory '*'
WORKDIR /work
