# syntax=docker/dockerfile:1

FROM node:26-alpine AS dependencies
WORKDIR /app
RUN npm install --global pnpm@10.14.0
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml vite.config.ts ./
COPY apps/server/package.json apps/server/package.json
COPY apps/web/package.json apps/web/package.json
COPY apps/desktop/package.json apps/desktop/package.json
COPY packages/updates packages/updates

FROM dependencies AS server-build
RUN pnpm --filter @conduit/server... install --frozen-lockfile
COPY apps/server apps/server
RUN pnpm --filter @conduit/server build \
    && pnpm --filter @conduit/server deploy --prod --legacy /prod/server

FROM dependencies AS web-build
ARG RELEASE_VERSION=development
ENV VITE_RELEASE_VERSION=$RELEASE_VERSION
RUN pnpm --filter conduit --filter @conduit/web... install --frozen-lockfile
COPY apps/web apps/web
COPY packages/core packages/core
RUN apk add --no-cache curl build-base
RUN curl https://sh.rustup.rs -sSf | sh -s -- -y --profile minimal --target wasm32-unknown-unknown
ENV PATH="/root/.cargo/bin:${PATH}"
# Prebuilt, because compiling wasm-pack takes longer than the rest of this stage.
RUN set -eu; \
    case "$(uname -m)" in \
      x86_64) sha256=2de6f571dc0dcaa5e141930310b2ac63be16d93712f74897c110399a16203adf ;; \
      aarch64) sha256=67add01f837e0f1596606dd03aa7ff923dbc66abc2504ae2b480c31d6702307a ;; \
      *) echo "No prebuilt wasm-pack for $(uname -m)" >&2; exit 1 ;; \
    esac; \
    name="wasm-pack-v0.15.2-$(uname -m)-unknown-linux-musl"; \
    curl -fsSLo /tmp/wasm-pack.tar.gz "https://github.com/wasm-bindgen/wasm-pack/releases/download/v0.15.2/$name.tar.gz"; \
    echo "$sha256  /tmp/wasm-pack.tar.gz" | sha256sum -c -; \
    tar -xzf /tmp/wasm-pack.tar.gz -C /usr/local/bin --strip-components=1 "$name/wasm-pack"; \
    rm /tmp/wasm-pack.tar.gz
RUN pnpm core:build && pnpm --filter @conduit/web build

FROM nginx:1.31-alpine AS web
ARG RELEASE_VERSION=development
ARG RELEASE_TAG
ARG RELEASE_REVISION
LABEL org.opencontainers.image.version=$RELEASE_VERSION \
      org.opencontainers.image.ref.name=$RELEASE_TAG \
      org.opencontainers.image.revision=$RELEASE_REVISION
COPY docker/nginx.conf /etc/nginx/conf.d/default.conf
COPY --from=web-build /app/apps/web/dist /usr/share/nginx/html
EXPOSE 8080

# Keep the API as the final stage for hosts that cannot select a build target.
FROM node:26-alpine AS server
ARG RELEASE_VERSION=development
ARG RELEASE_TAG
ARG RELEASE_REVISION
LABEL org.opencontainers.image.version=$RELEASE_VERSION \
      org.opencontainers.image.ref.name=$RELEASE_TAG \
      org.opencontainers.image.revision=$RELEASE_REVISION
ENV NODE_ENV=production CONDUIT_RELEASE_VERSION=$RELEASE_VERSION CONDUIT_RELEASE_REVISION=$RELEASE_REVISION
WORKDIR /app
COPY --from=server-build /prod/server ./
USER node
EXPOSE 3000
CMD ["sh", "-c", "node dist/migrate.js && exec node dist/index.js"]
