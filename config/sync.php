<?php

/*
 * Desktop sync API (sync-api/README.md).
 */
return [
    // Off: the /api/sync/v1 routes answer 404 and web changes record no revisions.
    'enabled' => (bool) env('SYNC_API_ENABLED', false),

    // OAuth client of the desktop (public, PKCE). The desktop needs this id to sign in; create
    // the client with `php artisan sync:oauth-client`.
    'oauth_client_id' => env('SYNC_OAUTH_CLIENT_ID', '0193a0f0-a1d0-7000-8000-00000000de5c'),

    // Shown in GET /meta → server.version
    'server_version' => env('SYNC_SERVER_VERSION', '1.0.0'),

    // Entity schema versions served (entities.json → schemaVersion)
    'schema_versions' => [1],

    'limits' => [
        'max_batch_changes' => (int) env('SYNC_MAX_BATCH_CHANGES', 500),
        'max_batch_bytes' => (int) env('SYNC_MAX_BATCH_BYTES', 8 * 1024 * 1024),
        'max_page_size' => (int) env('SYNC_MAX_PAGE_SIZE', 1000),
        'max_file_bytes' => (int) env('SYNC_MAX_FILE_BYTES', 50 * 1024 * 1024),
        'chunk_bytes' => (int) env('SYNC_CHUNK_BYTES', 4 * 1024 * 1024),
    ],

    // Tombstones are kept at least this long; older cursors get cursorExpired
    'tombstone_days' => 180,
    // Push responses kept for retries with the same batchId
    'batch_days' => 7,
    // An open upload expires after this many hours without a chunk
    'upload_hours' => 24,
];
