<?php

namespace App\Sync\Http;

use App\Models\Project;
use App\Models\ProjectReviewer;
use App\Models\User;
use App\Sync\ProjectSync;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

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

    /** api.json → projectSummary */
    public static function projectSummary(Project $project, User $user): array
    {
        $lastChange = DB::table('sync_records')->where('project_id', $project->id)->max('updated_at');
        $updatedAt = max(
            Carbon::parse($project->updated_at ?? $project->created_at ?? 'now', 'UTC'),
            $lastChange ? Carbon::parse($lastChange, 'UTC') : Carbon::createFromTimestamp(0)
        );

        return [
            'uuid' => $project->uuid,
            'name' => (string) $project->name,
            'role' => ProjectSync::isOwner($project, $user) ? 'owner' : 'collaborator',
            'owner' => self::user($project->user),
            'rev' => ProjectSync::currentRev($project),
            'updatedAt' => $updatedAt->utc()->format('Y-m-d\TH:i:s.v\Z'),
        ];
    }
}
