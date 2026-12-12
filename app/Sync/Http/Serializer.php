<?php

namespace App\Sync\Http;

use App\Models\ProjectReviewer;
use App\Models\User;

/**
 * Builds the bodies of the sync API (schemas/api.json, schemas/change.json).
 */
class Serializer
{
    /** common.json → user */
    public static function user(User $user): array
    {
        return [
            'uuid' => $user->uuid,
            'name' => $user->name,
            'initials' => ProjectReviewer::initialsFor($user->name),
        ];
    }
}
