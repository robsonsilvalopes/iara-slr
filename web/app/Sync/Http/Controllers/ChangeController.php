<?php

namespace App\Sync\Http\Controllers;

use App\Sync\EntityRegistry;
use App\Sync\Http\Problem;
use App\Sync\Mapping\RecordMapper;
use App\Sync\ProjectSync;
use App\Sync\Pull;
use App\Sync\Push;
use App\Sync\Revisions;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\Request;
use Illuminate\Http\Response;
use Illuminate\Support\Facades\DB;

/**
 * GET/POST /projects/{uuid}/changes (pull and push) and GET /projects/{uuid}/records/{entity}/{uuid}.
 */
class ChangeController
{
    public function __construct(private ProjectSync $projects, private Revisions $revisions)
    {
    }

    public function pull(Request $request, Pull $pull, string $project): JsonResponse
    {
        $project = $this->projects->find($project, $request->user());

        $limit = $request->query('limit');
        if ($limit !== null && (!ctype_digit((string) $limit) || (int) $limit < 1)) {
            throw new Problem(422, 'invalidRequest', 'limit must be a positive integer.');
        }
        $omit = $request->query('omit');
        if ($omit !== null && $omit !== 'aiIo') {
            throw new Problem(422, 'invalidRequest', 'omit accepts only aiIo.');
        }
        $since = $request->query('since');
        if ($since !== null && (!is_string($since) || strlen($since) > 200)) {
            throw new Problem(422, 'invalidRequest', 'Unknown cursor.');
        }

        $this->projects->prepare($project);

        return response()->json($pull->page($project, $since, $limit !== null ? (int) $limit : null, $omit === 'aiIo'));
    }

    public function push(Request $request, Push $push, string $project): Response
    {
        $user = $request->user();
        $project = $this->projects->find($project, $user);
        $this->projects->prepare($project);

        $body = $push->batch($project, $user, (string) $request->attributes->get('alrClientId'), $request->getContent());

        return new Response($body, 200, ['Content-Type' => 'application/json']);
    }

    public function record(Request $request, string $project, string $entity, string $uuid): JsonResponse
    {
        $project = $this->projects->find($project, $request->user());
        if (!EntityRegistry::has($entity)) {
            throw new Problem(404, 'notFound', 'Unknown entity.');
        }
        $this->projects->prepare($project);

        $definition = EntityRegistry::get($entity);
        $sync = DB::table('sync_records')->where('project_id', $project->id)->where('entity', $entity)->where('uuid', $uuid)->first();
        $row = $sync && $sync->deleted_at === null ? DB::table($definition->table)->where('id', $sync->record_id)->first() : null;
        if (!$sync || ($row !== null && !Pull::servable($definition, $row))) {
            throw new Problem(404, 'notFound', "No $entity $uuid in this project.");
        }

        return response()->json((new RecordMapper($project->id, $this->revisions))->record($definition, $sync, $row));
    }
}
