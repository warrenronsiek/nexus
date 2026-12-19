# @feature installation
# @spec docs/features/installation.md
# @feature runtime
# @feature persistence
# @spec docs/features/runtime.md
# @spec docs/features/persistence.md
FROM rust:1.88-trixie AS builder

RUN apt-get update \
    && apt-get install --yes --no-install-recommends libpq-dev pkg-config \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /build
COPY . .
ARG NEXUS_RELEASE_REVISION=""
ENV NEXUS_RELEASE_REVISION=${NEXUS_RELEASE_REVISION}
RUN cargo build --release --locked --bin nexus-sqlite-export \
    && cargo build --release --locked --no-default-features --features postgres --bin nexus-server

FROM debian:trixie-slim AS packages
RUN apt-get update \
    && apt-get upgrade --yes \
    && apt-get install --yes --no-install-recommends ca-certificates curl libpq5

COPY --from=builder /build/target/release/nexus-server /usr/local/bin/nexus-server
COPY --from=builder /build/target/release/nexus-sqlite-export /usr/local/bin/nexus-sqlite-export

# The watchdog probes with curl. Staging needs chmod, and the credential
# helpers atomically install credentials and verify secret ownership and mode.
RUN <<'ASSEMBLE'
set -eu
mkdir -p /runtime/usr/bin /runtime/etc/ssl/certs /runtime/var/lib/dpkg
ln -s usr/bin /runtime/bin
install -d -m 1777 /runtime/tmp
install -d -o 10001 -g 10001 /runtime/home/nexus /runtime/var/lib/nexus
printf 'root:x:0:0:root:/root:/bin/sh\nnexus:x:10001:10001:Nexus:/home/nexus:/bin/sh\n' >/runtime/etc/passwd
printf 'root:x:0:\nnexus:x:10001:\n' >/runtime/etc/group
cp -L --parents /etc/os-release /etc/nsswitch.conf /etc/ssl/certs/ca-certificates.crt /runtime/
cp --parents /usr/local/bin/nexus-server /usr/local/bin/nexus-sqlite-export /runtime/
for tool in dash curl chmod rm stat tr cat mktemp mv; do
    cp "/usr/bin/$tool" /runtime/usr/bin/
done
ln -s dash /runtime/usr/bin/sh

# Resolve the native dependency closure separately for each target architecture.
ldd /runtime/usr/bin/* /runtime/usr/local/bin/* >/tmp/linked
awk '/=> not found/ { exit 1 } /=> \// {print $3} /^[[:space:]]*\// && /\(0x/ {print $1}' /tmp/linked >/tmp/libraries
sort -u /tmp/libraries | xargs cp -L --parents -t /runtime

# Keep the distribution identity, package records and license notices for scanners.
{
    echo ca-certificates
    for file in /runtime/usr/bin/* /runtime/etc/os-release $(cat /tmp/libraries); do
        readlink -f "${file#/runtime}"
    done | xargs dpkg-query -S | sed 's/: .*//'
} | sort -u >/tmp/packages
while read -r package; do
    dpkg-query -s "$package"
    echo
    license=/usr/share/doc/${package%%:*}/copyright
    if [ -f "$license" ]; then cp -L --parents "$license" /runtime/; fi
done </tmp/packages >/runtime/var/lib/dpkg/status
ASSEMBLE

FROM scratch AS runtime
COPY --from=packages /runtime/ /
ENV PATH=/usr/local/bin:/usr/bin:/bin HOME=/home/nexus LANG=C.UTF-8

ARG NEXUS_RELEASE_REVISION="unknown"
LABEL org.opencontainers.image.source="https://github.com/warrenronsiek/nexus" \
      org.opencontainers.image.revision=${NEXUS_RELEASE_REVISION}

COPY --chmod=0755 scripts/docker-healthcheck.sh /usr/local/bin/nexus-healthcheck
COPY --chmod=0755 scripts/docker-import-sqlite.sh /usr/local/bin/nexus-import-sqlite

USER nexus
ENV NEXUS_SECRET_FILE=/var/lib/nexus/service.secret
ENV NEXUS_WEB_CREDENTIALS_FILE=/var/lib/nexus/web-credentials.json
ENV NEXUS_HEALTH_URL=http://127.0.0.1:7337/readyz
ENV NEXUS_HEALTH_READY_FILE=/tmp/nexus-readiness-observed
ENV NEXUS_IMPORT_SQLITE_IF_PRESENT=/var/lib/nexus-import/nexus.db
VOLUME ["/var/lib/nexus"]
EXPOSE 7337
# The server writes the readiness marker only after initialization. A bounded pre-ready
# watchdog also terminates a hung connect or migration; consecutive later failures signal
# its handled PID 1 so the restart policy establishes a fresh connection.
HEALTHCHECK --interval=10s --timeout=5s --start-period=15s --retries=3 \
    CMD ["nexus-healthcheck"]

ENTRYPOINT ["nexus-server"]
CMD ["--listen", "0.0.0.0:7337"]
