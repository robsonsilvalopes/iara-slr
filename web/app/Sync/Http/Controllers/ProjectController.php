<?php

namespace App\Sync\Http\Controllers;

use App\Models\Project;
use App\Models\ProjectReviewer;
use App\Models\User;
use App\Sync\Contract\SchemaValidator;
use App\Sync\EntityRegistry;
use App\Sync\Http\Problem;
use App\Sync\Http\Serializer;
use App\Sync\Mapping\MappingError;
use App\Sync\Mapping\RecordMapper;
use App\Sync\ProjectSync;
use App\Sync\Revisions;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\DB;

/**
 * GET/POST /projects, GET /projects/{uuid}/members and POST /projects/{uuid}/reviewers/claim.
 */
class ProjectController
{
    public function __construct(private ProjectSync $projects, private Revisions $revisions, private SchemaValidator $validator)
    {
    }

    /** The projects the account owns or collaborates on. */
    public function index(Request $request): JsonResponse
    {
        $user = $request->user();
        $projects = Project::query()
            ->where('user_id', $user->id)
            ->orWhereIn('id', DB::table('project_collaborators')->where('user_id', $user->id)->select('project_id'))
            ->with('user')
            ->orderBy('name')
            ->get();

        return response()->json(['projects' => $projects->map(fn (Project $p) => Serializer::projectSummary($p, $user))->values()]);
    }

    /** Sends a local project to the server: the token's account owns it, with the given reviewers. */
    public function store(Request $request): JsonResponse
    {
        $body = json_decode($request->getContent(), false);
        $errors = $this->validator->errors($body, 'api.json#/$defs/createProject');
        if ($errors) {
            throw new Problem(422, 'invalidRequest', implode('; ', $errors));
        }
        $user = $request->user();

        if (Project::where('uuid', $body->uuid)->exists() || DB::table('sync_records')->where('uuid', $body->uuid)->exists()) {
            throw new Problem(409, 'projectExists', 'A project with this uuid already exists.');
        }
        foreach ($body->reviewers as $uuid) {
            if (ProjectReviewer::where('uuid', $uuid)->exists() || DB::table('sync_records')->where('uuid', $uuid)->exists()) {
                throw new Problem(422, 'invalidRequest', "The reviewer $uuid already exists on the server.");
            }
        }

        $project = DB::transaction(function () use ($body, $user) {
            $mapper = new RecordMapper(0, $this->revisions);
            try {
                $columns = $mapper->columns(EntityRegistry::get('project'), get_object_vars($body->fields));
            } catch (MappingError $e) {
                throw new Problem(422, 'invalidRequest', $e->getMessage());
            }

            $project = new Project();
            $project->setRawAttributes($columns + ['uuid' => $body->uuid, 'user_id' => $user->id]);
            $project->save();

            // As the web does: the owner is also a collaborator
            $project->collaborators()->syncWithoutDetaching([$user->id]);

            foreach (array_values(array_unique($body->reviewers)) as $uuid) {
                ProjectReviewer::create([
                    'uuid' => $uuid,
                    'project_id' => $project->id,
                    'user_id' => $user->id,
                    'name' => $user->name,
                    'initials' => ProjectReviewer::initialsFor($user->name),
                ]);
            }

            return $project;
        });
        Cache::forget('menu_data_user_' . $user->id);

        $project = $project->fresh();
        $this->projects->prepare($project);
        $project->refresh();

        return response()->json([
            'project' => Serializer::projectSummary($project, $user),
            'cursor' => 'r' . ProjectSync::currentRev($project),
        ], 201);
    }

    /** Owner and collaborators, with the reviewers linked to each account. */
    public function members(Request $request, string $project): JsonResponse
    {
        $project = $this->projects->find($project, $request->user());
        $this->projects->prepare($project);

        $userIds = array_values(array_unique(array_merge(
            [(int) $project->user_id],
            array_map('intval', DB::table('project_collaborators')->where('project_id', $project->id)->pluck('user_id')->all())
        )));
        $reviewers = DB::table('project_reviewers')->where('project_id', $project->id)->whereNotNull('user_id')
            ->orderBy('id')->get(['uuid', 'user_id'])->groupBy('user_id');

        $members = [];
        foreach (User::whereIn('id', $userIds)->get()->sortBy(fn (User $u) => [$u->id !== (int) $project->user_id, $u->name]) as $user) {
            $members[] = [
                'user' => Serializer::user($user),
                'role' => (int) $user->id === (int) $project->user_id ? 'owner' : 'collaborator',
                'reviewers' => ($reviewers[$user->id] ?? collect())->pluck('uuid')->values()->all(),
            ];
        }

        return response()->json(['members' => $members]);
    }

    /** Links local reviewers to the token's account (fills user_uuid). */
    public function claim(Request $request, string $project): JsonResponse
    {
        $user = $request->user();
        $project = $this->projects->find($project, $user);
        $body = json_decode($request->getContent(), false);
        $errors = $this->validator->errors($body, 'api.json#/$defs/claimReviewers');
        if ($errors) {
            throw new Problem(422, 'invalidRequest', implode('; ', $errors));
        }
        $this->projects->prepare($project);

        $claimed = DB::transaction(function () use ($body, $project, $user) {
            $reviewers = [];
            foreach (array_values(array_unique($body->reviewers)) as $uuid) {
                $reviewer = ProjectReviewer::where('project_id', $project->id)->where('uuid', $uuid)->lockForUpdate()->first();
                if (!$reviewer) {
                    throw new Problem(422, 'invalidRequest', "No reviewer $uuid in this project: push its insert first.");
                }
                if ($reviewer->user_id !== null && (int) $reviewer->user_id !== (int) $user->id) {
                    throw new Problem(409, 'reviewerClaimed', "The reviewer $uuid is linked to another account.");
                }
                $reviewers[] = $reviewer;
            }

            foreach ($reviewers as $reviewer) {
                if ($reviewer->user_id === null) {
                    $this->revisions->actingAs($reviewers[0]->uuid, function () use ($reviewer, $user) {
                        $reviewer->user_id = $user->id;
                        $reviewer->save();
                    });
                }
            }

            return $reviewers;
        });

        $mapper = new RecordMapper($project->id, $this->revisions);
        $entity = EntityRegistry::get('reviewer');
        $records = [];
        foreach ($claimed as $reviewer) {
            $sync = DB::table('sync_records')->where('entity', 'reviewer')->where('uuid', $reviewer->uuid)->first();
            $records[] = $mapper->record($entity, $sync, DB::table('project_reviewers')->where('id', $reviewer->id)->first());
        }

        return response()->json(['reviewers' => $records]);
    }
}
