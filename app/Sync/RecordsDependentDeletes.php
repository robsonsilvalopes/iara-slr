<?php

namespace App\Sync;

/**
 * For models that are not synced but whose delete changes synced records through the database
 * (ON DELETE CASCADE or SET NULL): users and available models.
 */
trait RecordsDependentDeletes
{
    public ?array $syncDeleting = null;

    public static function bootRecordsDependentDeletes(): void
    {
        static::deleting(function ($model) {
            $model->syncDeleting = app(Revisions::class)->beforeDelete($model->getTable(), [$model->getKey()]);
        });

        static::deleted(function ($model) {
            app(Revisions::class)->afterDelete($model->syncDeleting);
            $model->syncDeleting = null;
        });
    }
}
