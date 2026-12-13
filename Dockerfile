# Image de production de Mistly ID (Coolify, ou tout hébergeur Docker).
# Service à part de mistly.cc : son conteneur, ses secrets et son volume ne sont partagés avec rien.

FROM rust:1-slim-bookworm AS build
WORKDIR /app
# dépendances seules d'abord (couche gardée en cache tant que Cargo.toml et Cargo.lock ne changent pas)
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs \
 && cargo build --release --locked \
 && rm -rf src
COPY src src
COPY public public
RUN touch src/main.rs && cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 --home /app mistid \
 && mkdir -p /app/data && chown mistid /app/data && chmod 700 /app/data
COPY --from=build /app/target/release/mistly-id /usr/local/bin/mistly-id
WORKDIR /app
# pas root : une faille ne donne pas la machine
USER mistid
ENV PORT=3100
# comptes et jetons (empreintes) : volume persistant, à sauvegarder (Coolify : Persistent Storage sur /app/data)
ENV MISTID_DATA_DIR=/app/data
EXPOSE 3100
CMD ["mistly-id"]
