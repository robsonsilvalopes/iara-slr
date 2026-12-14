#!/usr/bin/env bash
# Coolify: runs in the one-shot "migrate" container before app/queue.
set -u
cd /var/www/html

# Make sure DB_URL and the others come from the deploy environment, not from build caches.
php artisan optimize:clear --no-interaction 2>/dev/null || true

max_attempts=30
sleep_seconds=2

for attempt in $(seq 1 "${max_attempts}"); do
  if php artisan migrate --force --no-interaction; then
    exit 0
  fi
  echo "migrate: attempt ${attempt}/${max_attempts} failed, sleeping ${sleep_seconds}s..." >&2
  sleep "${sleep_seconds}"
done

echo "migrate: giving up after ${max_attempts} attempts" >&2
exit 1
