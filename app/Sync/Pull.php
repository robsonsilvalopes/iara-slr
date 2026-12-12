<?php

namespace App\Sync;

use App\Models\Project;
use App\Sync\Http\Problem;
use App\Sync\Mapping\RecordMapper;
use Illuminate\Support\Facades\DB;

/**
 * GET /projects/{uuid}/changes (README section 4): the current state of every record changed
 * after the cursor, in revision order, with tombstones; without `since`, the clone.
 *
 * Cursors are opaque to the client:
 *   r<rev>             incremental: records with a revision above <rev>, tombstones included
 *   c<snapshot>.<rev>  clone in progress: live records above <rev>, and the tombstones of
 *                      records deleted after the clone started (revision above <snapshot>)
 * The last page of a clone returns an r cursor.
 */
class Pull
{
    public function __construct(private Revisions $revisions)
    {
    }

    /** @return array{changes: list<array>, cursor: string, hasMore: bool} */
    public function page(Project $project, ?string $since, ?int $limit, bool $omitAiIo): array
    {
        $max = (int) config('sync.limits.max_page_size');
        $limit = max(1, min($limit ?? $max, $max));
        [$clone, $snapshot, $after] = $this->parseCursor($project, $since);

        $query = DB::table('sync_records')
            ->where('project_id', $project->id)
            ->where('rev', '>', $after)
            ->orderBy('rev')
            ->limit($limit + 1);
        if ($clone) {
            $query->where(fn ($q) => $q->whereNull('deleted_at')->orWhere('rev', '>', $snapshot));
        }
        $rows = $query->get();

        $hasMore = $rows->count() > $limit;
        $rows = $rows->take($limit);
        $lastRev = $rows->isEmpty() ? $after : (int) $rows->last()->rev;

        $changes = $this->serialize($project, $rows, $omitAiIo);

        if ($clone) {
            $cursor = $hasMore ? "c$snapshot.$lastRev" : 'r' . max($lastRev, $snapshot);
        } else {
            $cursor = 'r' . $lastRev;
        }

        return ['changes' => $changes, 'cursor' => $cursor, 'hasMore' => $hasMore];
    }

    /** @return array{0: bool, 1: int, 2: int} [clone, snapshot, after] */
    private function parseCursor(Project $project, ?string $since): array
    {
        $purged = (int) DB::table('projects')->where('id', $project->id)->value('sync_purged_rev');

        if ($since === null || $since === '') {
            return [true, ProjectSync::currentRev($project), 0];
        }
        if (preg_match('/^r(\d{1,19})$/', $since, $m)) {
            $after = (int) $m[1];
            if ($after < $purged) {
                throw new Problem(409, 'cursorExpired', 'The cursor is older than the kept tombstones: clone the project again.');
            }

            return [false, 0, $after];
        }
        if (preg_match('/^c(\d{1,19})\.(\d{1,19})$/', $since, $m)) {
            if ((int) $m[1] < $purged) {
                throw new Problem(409, 'cursorExpired', 'The clone started before the kept tombstones: clone the project again.');
            }

            return [true, (int) $m[1], (int) $m[2]];
        }

        throw new Problem(422, 'invalidRequest', 'Unknown cursor.');
    }

    /** Records of the sync_records rows, in the same order. */
    private function serialize(Project $project, $rows, bool $omitAiIo): array
    {
        $mapper = new RecordMapper($project->id, $this->revisions);

        // The web rows of the live records, loaded per entity
        $webRows = [];
        foreach ($rows->whereNull('deleted_at')->groupBy('entity') as $entity => $group) {
            $definition = EntityRegistry::get($entity);
            $loaded = DB::table($definition->table)->whereIn('id', $group->pluck('record_id')->filter()->all())->get()->keyBy('id');
            $mapper->prime($definition, $loaded);
            $webRows[$entity] = $loaded;
        }

        $changes = [];
        foreach ($rows as $sync) {
            $entity = EntityRegistry::get($sync->entity);
            $row = $sync->deleted_at === null ? ($webRows[$sync->entity][$sync->record_id] ?? null) : null;
            if ($row !== null && !self::servable($entity, $row)) {
                continue;
            }
            $changes[] = $mapper->record($entity, $sync, $row, $omitAiIo);
        }

        return $changes;
    }

    /** Rows the contract cannot represent stay out of the sync (a project template without a type). */
    public static function servable(Entity $entity, object $row): bool
    {
        return !($entity->name === 'template' && ($row->type === null || $row->project_id === null));
    }
}
