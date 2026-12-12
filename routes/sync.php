<?php

/*
 * Desktop sync API, under /api/sync/v1 (sync-api/openapi.yaml). Registered by
 * App\Providers\SyncServiceProvider only with SYNC_API_ENABLED.
 */

use App\Sync\Http\Controllers;
use App\Sync\Http\Middleware\IdentifyClient;
use App\Sync\Http\Middleware\RequireSchemaVersion;
use Illuminate\Support\Facades\Route;
use Laravel\Passport\Http\Middleware\CheckToken;

Route::middleware(['auth:api', CheckToken::using('sync'), IdentifyClient::class, 'throttle:sync'])->group(function () {
    Route::get('/meta', Controllers\MetaController::class)->name('meta');
});
