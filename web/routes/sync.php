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

$uuid = '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}';

Route::middleware(['auth:api', CheckToken::using('sync'), IdentifyClient::class, 'throttle:sync'])->group(function () use ($uuid) {
    Route::get('/meta', Controllers\MetaController::class)->name('meta');

    // Routes whose bodies depend on the entity schema version (ALR-Schema-Version)
    Route::middleware(RequireSchemaVersion::class)->group(function () use ($uuid) {
        Route::get('/projects', [Controllers\ProjectController::class, 'index'])->name('projects.index');
        Route::post('/projects', [Controllers\ProjectController::class, 'store'])->name('projects.store');
        Route::get('/projects/{project}/members', [Controllers\ProjectController::class, 'members'])->name('projects.members');
        Route::post('/projects/{project}/reviewers/claim', [Controllers\ProjectController::class, 'claim'])->name('projects.claim');
        Route::get('/projects/{project}/changes', [Controllers\ChangeController::class, 'pull'])->name('changes.pull');
        Route::post('/projects/{project}/changes', [Controllers\ChangeController::class, 'push'])->name('changes.push');
        Route::get('/projects/{project}/records/{entity}/{uuid}', [Controllers\ChangeController::class, 'record'])
            ->where('uuid', $uuid)->name('records.show');
    });

    Route::match(['GET', 'HEAD'], '/projects/{project}/files/{sha256}', [Controllers\FileController::class, 'show'])->name('files.show');
    Route::post('/projects/{project}/uploads', [Controllers\FileController::class, 'startUpload'])->name('uploads.store');
    Route::get('/projects/{project}/uploads/{upload}', [Controllers\FileController::class, 'showUpload'])->where('upload', $uuid)->name('uploads.show');
    Route::put('/projects/{project}/uploads/{upload}', [Controllers\FileController::class, 'putChunk'])->where('upload', $uuid)->name('uploads.chunk');
    Route::post('/projects/{project}/uploads/{upload}/complete', [Controllers\FileController::class, 'completeUpload'])->where('upload', $uuid)->name('uploads.complete');
});
