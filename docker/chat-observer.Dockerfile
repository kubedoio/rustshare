FROM node:26.15.1-alpine3.25@sha256:5f34ae846dc28d3666d2929d94301a3cf79ca946c36f467525ee869dfb171e33
RUN apk upgrade --no-cache busybox

WORKDIR /app
ENV NODE_ENV=production

COPY docker/chat-observer.package.json ./package.json
COPY docker/chat-observer.package-lock.json ./package-lock.json
RUN npm ci --omit=dev --ignore-scripts --no-audit --no-fund \
    && npm cache clean --force \
    && rm -rf /usr/local/lib/node_modules/npm /usr/local/bin/npm /usr/local/bin/npx

COPY frontend/scripts/buzz-observer.mjs \
     frontend/scripts/buzz-observer-policy.mjs \
     frontend/scripts/observer-log.mjs \
     frontend/scripts/chat-bootstrap.mjs \
     frontend/scripts/alpha-buzz-ops.mjs ./scripts/

ARG VERSION=dev
ARG REVISION=unknown

LABEL org.opencontainers.image.title="RustShare Chat Observer" \
      org.opencontainers.image.description="Elembra Chat event observer" \
      org.opencontainers.image.source="https://github.com/kubedoio/rustshare" \
      org.opencontainers.image.version="${VERSION}" \
      org.opencontainers.image.revision="${REVISION}"

USER node
EXPOSE 8091
HEALTHCHECK --interval=15s --timeout=3s --start-period=10s --retries=4 \
  CMD wget -q -O - http://127.0.0.1:8091/ready >/dev/null || exit 1

CMD ["node", "scripts/buzz-observer.mjs"]
