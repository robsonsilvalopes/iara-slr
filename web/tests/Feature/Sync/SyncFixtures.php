<?php

namespace Tests\Feature\Sync;

use App\Models\InclusionCriteria;
use App\Models\InitialScreening;
use App\Models\Project;
use App\Models\Study;
use App\Models\User;
use Illuminate\Support\Facades\DB;

/**
 * Projects and records for the sync tests.
 */
trait SyncFixtures
{
    protected function makeUser(string $name = 'Ana Souza'): User
    {
        return User::factory()->create(['name' => $name]);
    }

    protected function makeProject(User $owner, array $attributes = []): Project
    {
        $project = Project::create($attributes + [
            'user_id' => $owner->id,
            'name' => 'Systematic review',
            'quality_assessment' => false,
            'sample_calibration' => false,
            'search_date_limit' => false,
        ]);
        DB::table('project_collaborators')->insert(['project_id' => $project->id, 'user_id' => $owner->id]);

        return $project;
    }

    protected function addCollaborator(Project $project, User $user): void
    {
        DB::table('project_collaborators')->insert(['project_id' => $project->id, 'user_id' => $user->id]);
    }

    protected function makeStudy(Project $project, array $attributes = []): Study
    {
        return Study::create($attributes + [
            'project_id' => $project->id,
            'custom_id' => Study::generateNextCustomId($project->id),
            'name' => 'A study',
        ]);
    }

    protected function makeCriterion(Project $project, string $text = 'Uses LLMs'): InclusionCriteria
    {
        return InclusionCriteria::create([
            'project_id' => $project->id,
            'custom_id' => InclusionCriteria::generateNextCustomId($project->id),
            'inclusion_criteria' => $text,
        ]);
    }

    protected function makeScreening(Project $project, User $responsible, array $attributes = []): InitialScreening
    {
        return InitialScreening::create($attributes + [
            'project_id' => $project->id,
            'nome' => 'Screening',
            'tipo' => 'Human',
            'scope' => 'all',
            'responsavel_id' => $responsible->id,
            'data' => '2026-12-01',
        ]);
    }

    /** The sync_records row of a record. */
    protected function syncRecord(string $entity, string $uuid): ?object
    {
        return DB::table('sync_records')->where('entity', $entity)->where('uuid', $uuid)->first();
    }

    protected function projectRev(Project $project): ?int
    {
        $rev = DB::table('projects')->where('id', $project->id)->value('sync_rev');

        return $rev === null ? null : (int) $rev;
    }
}
