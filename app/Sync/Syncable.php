<?php

namespace App\Sync;

use Illuminate\Support\Str;

/**
 * For the models of synced tables: a uuid on creation, and the project revision recorded on
 * every save and delete made through Eloquent (Revisions does nothing for projects that never
 * synced). Writes through the query builder go through SyncWrites instead.
 */
trait Syncable
{
    /** Captured before a delete: the project and what the delete changes in other tables. */
    public ?array $syncDeleting = null;

    public static function bootSyncable(): void
    {
        static::creating(function ($model) {
            if (empty($model->uuid)) {
                $model->uuid = (string) Str::uuid7();
            }
        });

        static::saved(function ($model) {
            if ($model->wasRecentlyCreated || self::changedBeyondSync($model)) {
                app(Revisions::class)->changed($model->getTable(), [$model->getKey()]);
            }
        });

        static::deleting(function ($model) {
            $model->syncDeleting = app(Revisions::class)->beforeDelete($model->getTable(), [$model->getKey()]);
        });

        static::deleted(function ($model) {
            if ($model->syncDeleting !== null) {
                app(Revisions::class)->afterDelete($model->syncDeleting);
                $model->syncDeleting = null;
            }
        });
    }

    private static function changedBeyondSync($model): bool
    {
        return array_diff(array_keys($model->getChanges()), ['rev', 'uuid', 'updated_at']) !== [];
    }
}
