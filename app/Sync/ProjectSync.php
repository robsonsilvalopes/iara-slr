<?php

namespace App\Sync;

use App\Models\Project;
use App\Models\User;
use App\Sync\Http\Problem;
use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\DB;

/**
 * Access to a project through the sync API, and its preparation the first time it syncs.
 */
class ProjectSync
{
    public function __construct(private Revisions $revisions)
    {
    }

    /** The project of a URL uuid, for a member (owner or collaborator); 404 or 403 otherwise. */
    public function find(string $uuid, User $user): Project
    {
        $project = Project::where('uuid', $uuid)->first();
        if (!$project) {
            throw new Problem(404, 'notFound', 'No project with this uuid.');
        }
        if (!self::isMember($project, $user)) {
            throw new Problem(403, 'forbidden', 'The account is not a member of this project.');
        }

        return $project;
    }

    public static function isMember(Project $project, User $user): bool
    {
        return (int) $project->user_id === (int) $user->id
            || DB::table('project_collaborators')->where('project_id', $project->id)->where('user_id', $user->id)->exists();
    }

    public static function isOwner(Project $project, User $user): bool
    {
        return (int) $project->user_id === (int) $user->id;
    }

    /**
     * Makes a project ready to be served: the first time, fills the codes the contract requires
     * (custom_id) and indexes every record; afterwards, at most once a minute, records what the web
     * wrote around the recorder.
     */
    public function prepare(Project $project): void
    {
        if ($project->sync_rev === null && DB::table('projects')->where('id', $project->id)->value('sync_rev') === null) {
            $this->fillCustomIds($project);
            $this->revisions->initialize($project);
            $project->refresh();

            return;
        }

        Cache::lock('sync-catch-up:' . $project->id, 60)->get(function () use ($project) {
            if (Cache::add('sync-caught-up:' . $project->id, true, 60)) {
                $this->revisions->catchUp($project->id);
            }
        });
    }

    /** Records with no custom_id get the next free code (the contract requires one). */
    private function fillCustomIds(Project $project): void
    {
        foreach (EntityRegistry::all() as $entity) {
            if (!$entity->customIdModel) {
                continue;
            }
            $model = $entity->customIdModel;
            foreach ($model::where('project_id', $project->id)->where(fn ($q) => $q->whereNull('custom_id')->orWhere('custom_id', ''))->orderBy('id')->get() as $record) {
                $record->custom_id = $model::generateNextCustomId($project->id);
                $record->save();
            }
        }
    }

    /** The current revision of a project (0 when it never synced). */
    public static function currentRev(Project $project): int
    {
        return (int) DB::table('projects')->where('id', $project->id)->value('sync_rev');
    }
}
