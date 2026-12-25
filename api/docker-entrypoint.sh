#!/bin/sh
# Ensure mounted runtime/upload volumes are writable by the unprivileged API user, then drop root.
set -eu

mkdir -p /app/uploads /app/mta-runtime
chown appuser:appuser /app/uploads /app/mta-runtime 2>/dev/null || true

exec gosu appuser:appuser /usr/local/bin/hhzx_blog_api
