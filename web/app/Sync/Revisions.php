<?php

namespace App\Sync;

use App\Models\Project;
use App\Models\ProjectReviewer;
use App\Models\User;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\Auth;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Str;
use RuntimeException;

/**
 * The revision counter of each project (sync-api/README.md, section 4).
 *
 * Every change to a synced record, by the API or by the web, takes the next revision of its
 * project and writes it to the record (`rev`) and to its row in sync_records, the envelope and
 * tombstone of each record. A project whose sync_rev is null never synced: nothing is recorded
 * for it until initialize() indexes it, so the web does no extra writes for projects that do not
 * use the desktop.
 *
 * Revisions are taken with UPDATE … LAST_INSERT_ID() inside the transaction that records them:
 * the project row stays locked until the commit, so revisions become visible in order and a pull
 * cursor never skips a change committed later with a lower revision.
 */
class Revisions
{
    /**
     * Foreign keys with ON DELETE SET NULL between synced tables: deleting a row of the key
     * changes these rows, without any model event.
     */
    private const SET_NULL = [
        'search_strings' => [['studies', 'search_string_id']],
        'templates' => [
            ['initial_screenings', 'template_id'],
            ['final_screenings', 'template_id'],
            ['extractions', 'template_id'],
            ['quality_assessments', 'template_id'],
        ],
        'initial_calibrations' => [['initial_screenings', 'initial_calibration_id']],
        'initial_screenings' => [['initial_calibrations', 'approved_screening_id']],
        'available_models' => [
            ['initial_screenings', 'ai_model_id'],
            ['final_screenings', 'ai_model_id'],
            ['extractions', 'ai_model_id'],
            ['quality_assessments', 'ai_model_id'],
        ],
        'users' => [
            ['initial_calibrations', 'created_by'],
            ['initial_calibrations', 'approved_by'],
            ['initial_calibrations', 'consolidated_by'],
        ],
    ];

    /** Reviewer the changes of the current API request are attributed to (updatedBy). */
    private ?string $actingReviewer = null;

    public function enabled(): bool
    {
        return (bool) config('sync.enabled');
    }

    /** Runs $callback attributing its changes to the reviewer (the push's reviewerUuid). */
    public function actingAs(?string $reviewerUuid, callable $callback): mixed
    {
        $previous = $this->actingReviewer;
        $this->actingReviewer = $reviewerUuid;
        try {
            return $callback();
        } finally {
            $this->actingReviewer = $previous;
        }
    }

    /**
     * Records that the rows $ids of $table were inserted or updated.
     *
     * @param iterable<int> $ids
     */
    public function changed(string $table, iterable $ids): void
    {
        $ids = array_values(array_unique(array_map('intval', is_array($ids) ? $ids : iterator_to_array($ids))));
        if ($ids === [] || !$this->enabled()) {
            return;
        }
        $entity = EntityRegistry::forTable($table);
        if (!$entity) {
            return;
        }

        foreach (array_chunk($ids, 500) as $chunk) {
            foreach ($this->byActiveProject($entity, $this->locate($entity, $chunk)) as $projectId => $rows) {
                $this->record($projectId, $entity, $rows);
            }
        }
    }

    /**
     * Before deleting rows of $table: what the delete will need to record afterwards. The rows
     * and their project must be read now, while they and their parents still exist.
     *
     * @param iterable<int> $ids
     */
    public function beforeDelete(string $table, iterable $ids): ?array
    {
        $ids = array_values(array_unique(array_map('intval', is_array($ids) ? $ids : iterator_to_array($ids))));
        if ($ids === [] || !$this->enabled()) {
            return null;
        }

        $entity = EntityRegistry::forTable($table);
        $rows = $entity ? $this->byActiveProject($entity, $this->locate($entity, $ids)) : [];

        // Rows whose reference the database will set to null
        $setNull = [];
        foreach (self::SET_NULL[$table] ?? [] as [$childTable, $column]) {
            $childIds = DB::table($childTable)->whereIn($column, $ids)->pluck('id')->all();
            if ($childIds) {
                $setNull[$childTable] = array_merge($setNull[$childTable] ?? [], $childIds);
            }
        }

        // Projects whose records the database may delete in cascade (a user delete reaches the
        // runs they are responsible for, in any project)
        $projects = array_keys($rows);
        if ($table === 'users') {
            $projects = $this->activeProjectsOfUsers($ids);
        }

        return ['entity' => $entity?->name, 'rows' => $rows, 'setNull' => $setNull, 'projects' => $projects, 'table' => $table];
    }

    /** After the delete: the tombstones, the rows set to null, and the cascades of the database. */
    public function afterDelete(?array $pending): void
    {
        if ($pending === null) {
            return;
        }

        if ($pending['entity'] !== null) {
            $entity = EntityRegistry::get($pending['entity']);
            foreach ($pending['rows'] as $projectId => $rows) {
                $this->tombstone($projectId, $entity, $rows);
            }
        }

        foreach ($pending['setNull'] as $childTable => $childIds) {
            $this->changed($childTable, $childIds);
        }

        // Dependents the database deleted with ON DELETE CASCADE
        $descendants = $pending['entity'] !== null
            ? self::descendants($pending['entity'])
            : array_keys(EntityRegistry::all());
        foreach (array_unique($pending['projects']) as $projectId) {
            $this->reconcile((int) $projectId, $descendants);
        }
    }

    /**
     * Starts recording revisions for a project: gives every record a uuid, a revision and its row
     * in sync_records, and creates the reviewers of the owner, the collaborators and the users its
     * records refer to. Does nothing for a project already indexed.
     */
    public function initialize(Project $project): void
    {
        DB::transaction(function () use ($project) {
            $current = DB::table('projects')->where('id', $project->id)->lockForUpdate()->value('sync_rev');
            if ($current !== null) {
                return;
            }
            DB::table('projects')->where('id', $project->id)->update(['sync_rev' => 0]);
            $project->sync_rev = 0;

            foreach ($this->usersOfProject($project) as $userId) {
                $this->reviewerFor($project->id, $userId);
            }

            // Rows not recorded yet (the reviewers just created already were)
            foreach (EntityRegistry::all() as $entity) {
                $this->projectRows($entity, $project->id)->where($entity->table . '.rev', 0)->chunkById(500, function ($rows) use ($entity) {
                    $this->changed($entity->table, $rows->pluck('id')->all());
                }, $entity->table . '.id', 'id');
            }
        });
    }

    /**
     * Safety net before serving a project: records rows that never got a revision (written by
     * code that bypassed Syncable and SyncWrites) and tombstones records that disappeared.
     */
    public function catchUp(int $projectId): void
    {
        if (!$this->enabled()) {
            return;
        }
        foreach (EntityRegistry::all() as $entity) {
            $this->projectRows($entity, $projectId)
                ->where($entity->table . '.rev', 0)
                ->chunkById(500, fn ($rows) => $this->changed($entity->table, $rows->pluck('id')->all()), $entity->table . '.id', 'id');
        }
        $this->reconcile($projectId, array_keys(EntityRegistry::all()));
    }

    /** The reviewer of a user in a project, created (with the user's name) if missing. */
    public function reviewerFor(int $projectId, int $userId): ProjectReviewer
    {
        $reviewer = ProjectReviewer::where('project_id', $projectId)->where('user_id', $userId)->orderBy('id')->first();
        if ($reviewer) {
            return $reviewer;
        }

        $user = User::findOrFail($userId);

        return ProjectReviewer::create([
            'project_id' => $projectId,
            'user_id' => $userId,
            'name' => $user->name,
            'initials' => ProjectReviewer::initialsFor($user->name),
        ]);
    }

    /** A member joined a project: a project that syncs gives them a reviewer. */
    public function memberAdded(int $projectId, int $userId): void
    {
        if ($this->enabled() && $this->isActive($projectId)) {
            $this->reviewerFor($projectId, $userId);
        }
    }

    public function isActive(int $projectId): bool
    {
        return DB::table('projects')->where('id', $projectId)->whereNotNull('sync_rev')->exists();
    }

    /** Entities deleted in cascade when a record of $entity is deleted (not including itself). */
    public static function descendants(string $entity): array
    {
        if ($entity === 'project') {
            return array_values(array_diff(array_keys(EntityRegistry::all()), ['project']));
        }

        $setNull = [
            'study.search_string_uuid', 'initial_screening.template_uuid', 'final_screening.template_uuid',
            'extraction.template_uuid', 'quality_assessment.template_uuid', 'initial_screening.calibration_uuid',
            'initial_calibration.approved_screening_uuid',
        ];

        $found = [];
        $queue = [$entity];
        while ($queue) {
            $parent = array_shift($queue);
            foreach (EntityRegistry::all() as $child) {
                if (isset($found[$child->name])) {
                    continue;
                }
                $refersToParent = false;
                foreach ($child->references() as $field => $target) {
                    if ($target === $parent && !in_array("{$child->name}.$field", $setNull, true)) {
                        $refersToParent = true;
                    }
                }
                if ($child->run === ['phase' => true] && in_array($parent, ['initial_screening', 'final_screening'], true)) {
                    $refersToParent = true;
                }
                if ($refersToParent) {
                    $found[$child->name] = true;
                    $queue[] = $child->name;
                }
            }
        }

        return array_keys($found);
    }

    // ------------------------------------------------------------------------------------------

    /**
     * @param list<int> $ids
     * @return array<int, array{project_id: ?int, uuid: ?string}> by id
     */
    private function locate(Entity $entity, array $ids): array
    {
        $query = DB::table($entity->table . ' as t')->whereIn('t.id', $ids)->select('t.id', 't.uuid');
        if ($entity->table === 'projects') {
            $query->addSelect('t.id as project_id');
        } elseif ($entity->projectVia) {
            [$column, $parentTable] = $entity->projectVia;
            $query->leftJoin($parentTable . ' as p', 'p.id', '=', 't.' . $column)->addSelect('p.project_id');
        } else {
            $query->addSelect('t.project_id');
        }

        $rows = [];
        foreach ($query->get() as $row) {
            $rows[(int) $row->id] = ['project_id' => $row->project_id !== null ? (int) $row->project_id : null, 'uuid' => $row->uuid];
        }

        return $rows;
    }

    /** @return array<int, array<int, ?string>> project id => [record id => uuid], only projects that sync */
    private function byActiveProject(Entity $entity, array $located): array
    {
        $projectIds = array_values(array_unique(array_filter(array_column($located, 'project_id'))));
        if ($projectIds === []) {
            return [];
        }
        $active = DB::table('projects')->whereIn('id', $projectIds)->whereNotNull('sync_rev')->pluck('id')->map(fn ($id) => (int) $id)->all();

        $grouped = [];
        foreach ($located as $id => $row) {
            if ($row['project_id'] !== null && in_array($row['project_id'], $active, true)) {
                $grouped[$row['project_id']][$id] = $row['uuid'];
            }
        }

        return $grouped;
    }

    /** @param array<int, ?string> $rows record id => uuid */
    private function record(int $projectId, Entity $entity, array $rows): void
    {
        DB::transaction(function () use ($projectId, $entity, $rows) {
            $rev = $this->allocate($projectId, count($rows));
            $now = self::now();
            $by = $this->updatedBy($projectId);

            $revCases = [];
            $uuidCases = [];
            $records = [];
            foreach ($rows as $id => $uuid) {
                $uuid = $uuid ?: (string) Str::uuid7();
                $revCases[$id] = $rev;
                $uuidCases[$id] = $uuid;
                $records[] = [
                    'project_id' => $projectId,
                    'entity' => $entity->name,
                    'uuid' => $uuid,
                    'record_id' => $id,
                    'rev' => $rev,
                    'created_at' => $now,
                    'updated_at' => $now,
                    'updated_by' => $by,
                    'deleted_at' => null,
                ];
                $rev++;
            }

            $this->updateByCase($entity->table, ['rev' => $revCases, 'uuid' => $uuidCases]);
            DB::table('sync_records')->upsert($records, ['entity', 'uuid'], ['record_id', 'rev', 'updated_at', 'updated_by']);
        });
    }

    /** @param array<int, ?string> $rows record id => uuid */
    private function tombstone(int $projectId, Entity $entity, array $rows): void
    {
        $rows = array_filter($rows);
        if ($rows === [] || !$this->isActive($projectId)) {
            return;
        }

        DB::transaction(function () use ($projectId, $entity, $rows) {
            $rev = $this->allocate($projectId, count($rows));
            $now = self::now();
            $by = $this->updatedBy($projectId);

            foreach ($rows as $uuid) {
                $updated = DB::table('sync_records')->where('entity', $entity->name)->where('uuid', $uuid)
                    ->update(['record_id' => null, 'rev' => $rev, 'updated_at' => $now, 'updated_by' => $by, 'deleted_at' => $now]);
                if ($updated === 0) {
                    DB::table('sync_records')->insert([
                        'project_id' => $projectId, 'entity' => $entity->name, 'uuid' => $uuid, 'record_id' => null,
                        'rev' => $rev, 'created_at' => $now, 'updated_at' => $now, 'updated_by' => $by, 'deleted_at' => $now,
                    ]);
                }
                $rev++;
            }
        });
    }

    /** Tombstones the live records of these entities whose row no longer exists. */
    private function reconcile(int $projectId, array $entityNames): void
    {
        if (!$this->isActive($projectId)) {
            return;
        }
        foreach ($entityNames as $name) {
            $entity = EntityRegistry::get($name);
            $gone = DB::table('sync_records as r')
                ->leftJoin($entity->table . ' as t', 't.id', '=', 'r.record_id')
                ->where('r.project_id', $projectId)
                ->where('r.entity', $name)
                ->whereNull('r.deleted_at')
                ->whereNull('t.id')
                ->pluck('r.uuid', 'r.record_id')
                ->all();
            if ($gone) {
                $this->tombstone($projectId, $entity, $gone);
            }
        }
    }

    /** Takes $count revisions of the project; returns the first. */
    private function allocate(int $projectId, int $count): int
    {
        $affected = DB::update(
            'UPDATE projects SET sync_rev = LAST_INSERT_ID(sync_rev + ?) WHERE id = ? AND sync_rev IS NOT NULL',
            [$count, $projectId]
        );
        if ($affected !== 1) {
            throw new RuntimeException("Project $projectId does not record revisions");
        }
        $last = (int) DB::selectOne('SELECT LAST_INSERT_ID() AS v')->v;

        return $last - $count + 1;
    }

    private function updatedBy(int $projectId): ?string
    {
        if ($this->actingReviewer !== null) {
            return $this->actingReviewer;
        }
        $userId = Auth::id();

        return $userId ? $this->reviewerFor($projectId, (int) $userId)->uuid : null;
    }

    /** @param array<string, array<int, mixed>> $columns column => [id => value] */
    private function updateByCase(string $table, array $columns): void
    {
        $ids = array_keys(reset($columns));
        $sets = [];
        $bindings = [];
        foreach ($columns as $column => $values) {
            $cases = [];
            foreach ($values as $id => $value) {
                $cases[] = 'WHEN ? THEN ?';
                array_push($bindings, $id, $value);
            }
            $sets[] = "`$column` = CASE `id` " . implode(' ', $cases) . ' END';
        }
        $placeholders = implode(',', array_fill(0, count($ids), '?'));
        DB::update("UPDATE `$table` SET " . implode(', ', $sets) . " WHERE `id` IN ($placeholders)", array_merge($bindings, $ids));
    }

    /** Rows of an entity in a project (query over its table, aliased by its own name). */
    private function projectRows(Entity $entity, int $projectId)
    {
        $query = DB::table($entity->table)->select($entity->table . '.id');
        if ($entity->table === 'projects') {
            return $query->where('projects.id', $projectId);
        }
        if ($entity->projectVia) {
            [$column, $parentTable] = $entity->projectVia;

            return $query->join($parentTable . ' as sync_parent', 'sync_parent.id', '=', $entity->table . '.' . $column)
                ->where('sync_parent.project_id', $projectId);
        }

        return $query->where($entity->table . '.project_id', $projectId);
    }

    /** Owner, collaborators and every user a record of the project refers to. */
    private function usersOfProject(Project $project): array
    {
        $ids = [(int) $project->user_id];
        $ids = array_merge($ids, DB::table('project_collaborators')->where('project_id', $project->id)->pluck('user_id')->all());
        foreach (EntityRegistry::all() as $entity) {
            foreach ($entity->fields as [$column, $type]) {
                if ($type === 'reviewer') {
                    $qualified = $entity->table . '.' . $column;
                    $ids = array_merge($ids, $this->projectRows($entity, $project->id)
                        ->whereNotNull($qualified)->select($qualified)->distinct()->pluck($column)->all());
                }
            }
        }

        return array_values(array_unique(array_map('intval', $ids)));
    }

    private function activeProjectsOfUsers(array $userIds): array
    {
        $projects = DB::table('projects')->whereNotNull('sync_rev')
            ->where(function ($q) use ($userIds) {
                $q->whereIn('user_id', $userIds)
                    ->orWhereIn('id', DB::table('project_collaborators')->whereIn('user_id', $userIds)->select('project_id'))
                    ->orWhereIn('id', DB::table('project_reviewers')->whereIn('user_id', $userIds)->select('project_id'));
            })
            ->pluck('id')->all();

        return array_map('intval', $projects);
    }

    public static function now(): string
    {
        return Carbon::now('UTC')->format('Y-m-d H:i:s.v');
    }
}
