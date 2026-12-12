<?php

namespace App\Sync;

use App\Models\Project;
use App\Models\User;
use App\Sync\Contract\SchemaValidator;
use App\Sync\Http\Problem;
use App\Sync\Mapping\MappingError;
use App\Sync\Mapping\RecordMapper;
use Illuminate\Database\QueryException;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;
use stdClass;
use Throwable;

/**
 * POST /projects/{uuid}/changes (README section 5): applies a batch of the client's outbox, one
 * transaction per change, and answers one result per change, in order. The response of a batchId
 * is stored, so a batch sent again returns it without applying anything twice.
 *
 * Each change is checked in this order: permission (section 6), schema, rules (section 5.3).
 */
class Push
{
    private const UUID = '/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/';

    /** Field pairs that are stored together in one web column (or a pair of columns). */
    private const PAIRS = [['model_id', 'model_name'], ['phase', 'screening_uuid']];

    /** A batch whose response never got stored after this long is applied again. */
    private const STALE_BATCH_SECONDS = 600;

    private Project $project;
    private User $user;
    private string $clientId;
    private RecordMapper $mapper;

    /** @var array<string, list<string>> */
    private static array $columns = [];

    public function __construct(private Revisions $revisions, private SchemaValidator $validator, private Files $files)
    {
    }

    /** The response body (JSON) for a raw push request. */
    public function batch(Project $project, User $user, string $clientId, string $raw): string
    {
        $this->project = $project;
        $this->user = $user;
        $this->clientId = $clientId;
        $this->mapper = new RecordMapper($project->id, $this->revisions);

        if (strlen($raw) > (int) config('sync.limits.max_batch_bytes')) {
            throw new Problem(413, 'batchTooLarge', 'The batch is larger than limits.maxBatchBytes.');
        }
        $body = $this->envelope($raw);
        $hash = hash('sha256', json_encode(self::canonical($body), JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRESERVE_ZERO_FRACTION));

        $stored = $this->claim($body->batchId, $hash);
        if ($stored !== null) {
            return $stored;
        }

        try {
            $results = [];
            foreach ($body->changes as $change) {
                $results[] = $this->change($change);
            }
        } catch (Throwable $e) {
            DB::table('sync_batches')->where('batch_id', $body->batchId)->whereNull('response')->delete();
            throw $e;
        }

        $response = json_encode(['batchId' => $body->batchId, 'results' => $results],
            JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRESERVE_ZERO_FRACTION | JSON_THROW_ON_ERROR);
        DB::table('sync_batches')->where('batch_id', $body->batchId)->update(['response' => $response]);

        return $response;
    }

    // ------------------------------------------------------------------------------------------
    // The batch

    /** The request, with what every change needs to get a result: entity, uuid and op. */
    private function envelope(string $raw): stdClass
    {
        $body = json_decode($raw, false);
        if (!$body instanceof stdClass) {
            throw new Problem(422, 'invalidRequest', 'The body must be a JSON object.');
        }
        $extra = array_diff(array_keys(get_object_vars($body)), ['batchId', 'changes']);
        if ($extra) {
            throw new Problem(422, 'invalidRequest', 'Unknown members: ' . implode(', ', $extra) . '.');
        }
        if (!is_string($body->batchId ?? null) || !preg_match(self::UUID, $body->batchId)) {
            throw new Problem(422, 'invalidRequest', 'batchId must be a uuid.');
        }
        if (!is_array($body->changes ?? null) || $body->changes === []) {
            throw new Problem(422, 'invalidRequest', 'changes must be a non-empty list.');
        }
        if (count($body->changes) > (int) config('sync.limits.max_batch_changes')) {
            throw new Problem(413, 'batchTooLarge', 'The batch has more than limits.maxBatchChanges changes.');
        }
        foreach ($body->changes as $i => $change) {
            if (!$change instanceof stdClass
                || !is_string($change->entity ?? null) || !EntityRegistry::has($change->entity)
                || !is_string($change->uuid ?? null) || !preg_match(self::UUID, $change->uuid)
                || !in_array($change->op ?? null, ['insert', 'update', 'delete'], true)) {
                throw new Problem(422, 'invalidRequest', "changes[$i] needs a known entity, a uuid and an op.");
            }
        }

        return $body;
    }

    /**
     * Takes the batchId for this request. Returns the stored response of a batch already applied,
     * or null when this request applies it.
     */
    private function claim(string $batchId, string $hash): ?string
    {
        $row = [
            'batch_id' => $batchId,
            'project_id' => $this->project->id,
            'user_id' => $this->user->id,
            'request_hash' => $hash,
            'response' => null,
            'created_at' => Carbon::now(),
        ];
        if (DB::table('sync_batches')->insertOrIgnore($row) === 1) {
            return null;
        }

        $existing = DB::table('sync_batches')->where('batch_id', $batchId)->first();
        if (!$existing) {
            return $this->claim($batchId, $hash); // pruned in between
        }
        if ((int) $existing->project_id !== (int) $this->project->id || (int) $existing->user_id !== (int) $this->user->id
            || $existing->request_hash !== $hash) {
            throw new Problem(409, 'batchIdReused', 'This batchId was already used with other changes.');
        }
        if ($existing->response !== null) {
            return $existing->response;
        }

        // Still being applied by another request, unless that request died long ago
        $stale = Carbon::parse($existing->created_at)->addSeconds(self::STALE_BATCH_SECONDS)->isPast();
        if ($stale && DB::table('sync_batches')->where('batch_id', $batchId)->whereNull('response')
            ->where('created_at', $existing->created_at)->update(['created_at' => Carbon::now()]) === 1) {
            return null;
        }

        throw new Problem(429, 'rateLimited', 'This batch is still being applied: send it again later.', [], ['Retry-After' => '5']);
    }

    // ------------------------------------------------------------------------------------------
    // One change

    private function change(stdClass $change): array
    {
        $entity = EntityRegistry::get($change->entity);
        $result = ['entity' => $entity->name, 'uuid' => $change->uuid];

        try {
            return DB::transaction(function () use ($entity, $change, $result) {
                $sync = DB::table('sync_records')->where('entity', $entity->name)->where('uuid', $change->uuid)->lockForUpdate()->first();
                if ($sync !== null && (int) $sync->project_id !== (int) $this->project->id) {
                    $sync = false; // a record of another project: this project does not have it
                }

                $this->authorize($entity, $change, $sync ?: null);

                $errors = $this->validator->errors($change, 'change.json#/$defs/pushChange');
                if ($errors) {
                    throw new MappingError('schema', implode('; ', $errors));
                }

                return $this->revisions->actingAs($this->actor($change), fn () => match ($change->op) {
                    'insert' => $this->insert($entity, $change, $sync, $result),
                    'update' => $this->update($entity, $change, $sync ?: null, $result),
                    'delete' => $this->delete($entity, $change, $sync ?: null, $result),
                });
            });
        } catch (MappingError $e) {
            return $result + ['status' => $e->status, 'code' => $e->resultCode, 'message' => $e->getMessage()];
        } catch (QueryException $e) {
            // A constraint of the web database the contract does not describe
            if (str_starts_with((string) $e->getCode(), '23')) {
                return $result + ['status' => 'invalid', 'code' => 'schema', 'message' => 'Refused by the database: ' . ($e->errorInfo[2] ?? $e->getMessage())];
            }
            throw $e;
        }
    }

    /**
     * @param object|false|null $sync the sync_records row; false when the uuid belongs to another project
     */
    private function insert(Entity $entity, stdClass $change, object|false|null $sync, array $result): array
    {
        $fields = get_object_vars($change->fields);

        if ($sync !== null || DB::table($entity->table)->where('uuid', $change->uuid)->exists()) {
            if ($sync && $sync->deleted_at === null && $this->isOwnCopy($entity, $sync)) {
                return $this->overwrite($entity, $sync, $fields, $result);
            }
            throw new MappingError('alreadyExists', "The $entity->name $change->uuid already exists.");
        }
        if ($entity->name === 'project') {
            throw new MappingError('schema', 'A project is created with POST /projects.');
        }

        $columns = $this->columnsFor($entity, $fields, null);
        if (!$entity->projectVia) {
            $columns['project_id'] = $this->project->id;
        }
        if ($entity->name === 'template') {
            $columns['user_id'] = $this->project->user_id;
        }

        $existing = $this->duplicateOf($entity, $columns, null);
        if ($existing !== null) {
            return $result + ['status' => 'duplicate', 'existingUuid' => $existing];
        }

        $normalized = $this->normalizeCustomId($entity, $columns, null);
        if ($entity->name === 'study') {
            $this->attachPdf($columns, $fields, null);
        }

        $this->write($entity, null, $columns, $change->uuid);

        $accepted = $result + ['status' => 'accepted', 'rev' => $this->revOf($entity, $change->uuid)];
        if ($normalized) {
            $accepted['normalized'] = (object) $normalized;
        }

        return $accepted;
    }

    private function update(Entity $entity, stdClass $change, ?object $sync, array $result): array
    {
        if ($sync === null) {
            throw new MappingError('unknownRecord', "No $entity->name $change->uuid in this project.");
        }
        $row = $sync->deleted_at === null ? DB::table($entity->table)->where('id', $sync->record_id)->first() : null;
        if ($row === null) {
            return $result + ['status' => 'conflict', 'conflict' => [
                'kind' => 'deletedRemotely',
                'server' => $this->mapper->record($entity, $sync, null),
            ]];
        }

        [$current] = $this->mapper->fields($entity, $row);
        $fields = get_object_vars($change->fields);
        $base = get_object_vars($change->base);

        $apply = [];
        $conflicts = [];
        foreach ($fields as $field => $value) {
            if (!array_key_exists($field, $entity->fields) || $entity->fields[$field][1] === 'userUuid') {
                continue; // user_uuid is written only by the server (/reviewers/claim)
            }
            $server = $current[$field] ?? null;
            $type = $entity->fields[$field][1];
            if (self::same($server, $value, $type)) {
                continue;
            }
            if (array_key_exists($field, $base) && self::same($server, $base[$field], $type)) {
                $apply[$field] = $value;
            } else {
                $conflicts[] = $field;
            }
        }

        // A pair is applied whole: the missing half keeps the server value, and a conflict on one
        // half is a conflict on both
        foreach (self::PAIRS as $pair) {
            $inApply = array_values(array_intersect($pair, array_keys($apply)));
            if ($inApply === [] || !isset($entity->fields[$pair[0]])) {
                continue;
            }
            if (array_intersect($pair, $conflicts)) {
                foreach ($inApply as $field) {
                    unset($apply[$field]);
                    $conflicts[] = $field;
                }
                continue;
            }
            foreach ($pair as $field) {
                if (!array_key_exists($field, $apply)) {
                    $apply[$field] = $current[$field] ?? null;
                }
            }
        }
        $conflicts = array_values(array_unique($conflicts));

        $normalized = [];
        if ($apply) {
            $columns = $this->columnsFor($entity, $apply, $row);
            $normalized = $this->normalizeCustomId($entity, $columns, (int) $row->id);
            if ($entity->name === 'study') {
                $this->attachPdf($columns, $apply, $row);
            }
            $this->write($entity, (int) $row->id, $columns, null);
        }
        $rev = $this->revOf($entity, $change->uuid);

        if ($conflicts === []) {
            $accepted = $result + ['status' => 'accepted', 'rev' => $rev];
            if ($normalized) {
                $accepted['normalized'] = (object) $normalized;
            }

            return $accepted;
        }

        $conflict = $result + [
            'status' => 'conflict',
            'applied' => array_values(array_diff(array_keys($apply), $conflicts)),
            'conflict' => ['kind' => 'fields', 'fields' => $conflicts, 'server' => $this->currentRecord($entity, $change->uuid)],
        ];
        if ($apply) {
            $conflict['rev'] = $rev;
        }

        return $conflict;
    }

    private function delete(Entity $entity, stdClass $change, ?object $sync, array $result): array
    {
        if ($sync === null || $sync->deleted_at !== null) {
            $rev = $sync?->rev ?? ProjectSync::currentRev($this->project);

            return $result + ['status' => 'accepted', 'rev' => max(1, (int) $rev)];
        }
        if ($entity->name === 'project') {
            throw new MappingError('schema', 'A project is deleted on the web.');
        }
        if ((int) $sync->rev !== (int) $change->baseRev) {
            return $result + ['status' => 'conflict', 'conflict' => [
                'kind' => 'editedRemotely',
                'server' => $this->currentRecord($entity, $change->uuid),
            ]];
        }

        $row = DB::table($entity->table)->where('id', $sync->record_id)->first();
        if ($row !== null) {
            if ($entity->model) {
                $entity->model::query()->whereKey($row->id)->first()?->delete();
            } else {
                SyncWrites::delete(DB::table($entity->table)->where('id', $row->id));
            }
            if ($entity->name === 'study' && !empty($row->pdf_path)) {
                DB::afterCommit(fn () => $this->files->deleteQuietly($row->pdf_path));
            }
        }

        return $result + ['status' => 'accepted', 'rev' => max(1, (int) $this->revOf($entity, $change->uuid))];
    }

    // ------------------------------------------------------------------------------------------
    // Permissions (README section 6)

    private function authorize(Entity $entity, stdClass $change, ?object $sync): void
    {
        $owner = ProjectSync::isOwner($this->project, $this->user);

        if ($entity->writer === 'owner') {
            if (!$owner) {
                throw MappingError::forbidden('notOwner', "Only the project owner changes $entity->name records.");
            }
            if ($entity->isRun() && $change->op !== 'delete') {
                $this->authorizeExecutor($entity, $change, $sync);
            }

            return;
        }

        if ($entity->writer === 'self') {
            if ($change->op === 'insert' || $sync === null || $sync->deleted_at !== null) {
                return; // any member inserts a reviewer; the rules answer for unknown records
            }
            $reviewer = DB::table('project_reviewers')->where('id', $sync->record_id)->first();
            if ($reviewer === null) {
                return;
            }
            // The linked account changes its reviewer; a reviewer not linked yet is the owner's to edit
            $allowed = $reviewer->user_id === null ? $owner : (int) $reviewer->user_id === (int) $this->user->id;
            if (!$allowed) {
                throw MappingError::forbidden('notReviewerOwner', 'Only the account linked to this reviewer changes it.');
            }

            return;
        }

        // writer = run: the runs the change touches, before and after it
        foreach ($this->runsOf($entity, $change, $sync) as [$runEntity, $runId]) {
            $run = DB::table($runEntity->table)->where('id', $runId)->first();
            if ($run === null) {
                continue;
            }
            $kind = $run->{$runEntity->fields['kind'][0]};
            $responsible = (int) $run->{$runEntity->fields['reviewer_uuid'][0]};
            if ($kind !== 'Human' && $run->executor !== 'client:' . $this->clientId) {
                throw MappingError::forbidden('executorMismatch', 'Only the executor of this AI run writes its results (' . ($run->executor ?? 'none') . ').');
            }
            if ($responsible !== (int) $this->user->id) {
                throw MappingError::forbidden('notRunWriter', 'Only the account responsible for this run writes its results.');
            }
        }
    }

    /**
     * A run processed by a desktop (`client:<id>`) must be processed by an installation of the
     * responsible person: each person uses their own API key (README section 6).
     */
    private function authorizeExecutor(Entity $entity, stdClass $change, ?object $sync): void
    {
        $fields = $change->fields instanceof stdClass ? get_object_vars($change->fields) : [];
        if (!array_intersect(['executor', 'kind', 'reviewer_uuid'], array_keys($fields))) {
            return;
        }
        $row = $sync && $sync->deleted_at === null ? DB::table($entity->table)->where('id', $sync->record_id)->first() : null;

        $kind = $fields['kind'] ?? ($row ? (RecordMapper::KINDS[$row->{$entity->fields['kind'][0]}] ?? null) : null);
        $executor = array_key_exists('executor', $fields) ? $fields['executor'] : $row?->executor;
        if ($kind === 'human' || !is_string($executor) || !preg_match('/^client:(' . trim(self::UUID, '/^$') . ')$/', $executor, $m)) {
            return;
        }

        $responsible = isset($fields['reviewer_uuid']) && is_string($fields['reviewer_uuid'])
            ? $this->mapper->userOfReviewer($fields['reviewer_uuid'], 'reviewer_uuid')
            : ($row ? (int) $row->{$entity->fields['reviewer_uuid'][0]} : null);
        if ($responsible === null) {
            return;
        }
        $isTheirs = DB::table('sync_devices')->where('user_id', $responsible)->where('client_id', $m[1])->exists();
        if (!$isTheirs) {
            throw MappingError::forbidden('executorMismatch', "$executor is not a desktop of the person responsible for the run.");
        }
    }

    /** @return list<array{0: Entity, 1: int}> the runs of a per-study result, before and after the change */
    private function runsOf(Entity $entity, stdClass $change, ?object $sync): array
    {
        $runs = [];
        $fields = $change->fields instanceof stdClass ? get_object_vars($change->fields) : [];

        if ($sync !== null && $sync->deleted_at === null) {
            $row = DB::table($entity->table)->where('id', $sync->record_id)->first();
            if ($row !== null) {
                if (isset($entity->run['phase'])) {
                    $runs[] = $row->initial_screening_id !== null
                        ? [EntityRegistry::get('initial_screening'), (int) $row->initial_screening_id]
                        : [EntityRegistry::get('final_screening'), (int) $row->final_screening_id];
                } else {
                    $runs[] = [EntityRegistry::get($entity->run['run']), (int) $row->{$entity->run['column']}];
                }
            }
        }

        if ($change->op !== 'delete') {
            if (isset($entity->run['phase'])) {
                if (is_string($fields['screening_uuid'] ?? null) && in_array($fields['phase'] ?? null, ['initial', 'final'], true)) {
                    $runEntity = EntityRegistry::get($fields['phase'] . '_screening');
                    $runs[] = [$runEntity, $this->mapper->idOf($runEntity->name, $fields['screening_uuid'], 'screening_uuid')];
                }
            } else {
                $runEntity = EntityRegistry::get($entity->run['run']);
                foreach ($entity->fields as $field => $spec) {
                    if ($spec[0] === $entity->run['column'] && is_string($fields[$field] ?? null)) {
                        $runs[] = [$runEntity, $this->mapper->idOf($runEntity->name, $fields[$field], $field)];
                    }
                }
            }
        }

        return $runs;
    }

    /** The reviewer the change is attributed to (updatedBy): the pushed one, if it can be this account's. */
    private function actor(stdClass $change): string
    {
        $uuid = $change->reviewerUuid;
        $reviewer = $this->mapper->reviewer($uuid);
        if ($reviewer !== null && ($reviewer->user_id === null || (int) $reviewer->user_id === (int) $this->user->id)) {
            return $uuid;
        }
        if ($reviewer === null && $change->entity === 'reviewer' && $change->op === 'insert' && $change->uuid === $uuid) {
            return $uuid; // the reviewer being created
        }

        return $this->revisions->reviewerFor($this->project->id, $this->user->id)->uuid;
    }

    // ------------------------------------------------------------------------------------------
    // Writing

    /** Web columns of contract fields; runs resolve their model with the responsible account. */
    private function columnsFor(Entity $entity, array $fields, ?object $row): array
    {
        $responsible = null;
        $kind = null;
        if ($entity->isRun()) {
            $kind = $fields['kind'] ?? ($row ? (RecordMapper::KINDS[$row->{$entity->fields['kind'][0]}] ?? null) : null);
            $responsible = isset($fields['reviewer_uuid'])
                ? $this->mapper->userOfReviewer($fields['reviewer_uuid'], 'reviewer_uuid')
                : ($row ? (int) $row->{$entity->fields['reviewer_uuid'][0]} : null);
        }

        return $this->mapper->columns($entity, $fields, $responsible, $kind);
    }

    /** Inserts (id null) or updates a row, through the model when there is one so the web's hooks run. */
    private function write(Entity $entity, ?int $id, array $columns, ?string $uuid): int
    {
        if ($entity->model) {
            $class = $entity->model;
            $model = $id !== null ? $class::query()->findOrFail($id) : new $class();
            if ($id === null) {
                $columns['uuid'] = $uuid;
            }
            $model->setRawAttributes(array_merge($model->getAttributes(), $columns));
            $model->save();

            return (int) $model->getKey();
        }

        $now = Carbon::now();
        if (in_array('updated_at', self::columnsOf($entity->table), true)) {
            $columns['updated_at'] = $now;
        }
        if ($id !== null) {
            SyncWrites::update(DB::table($entity->table)->where('id', $id), $columns);

            return $id;
        }
        if (in_array('created_at', self::columnsOf($entity->table), true)) {
            $columns['created_at'] = $now;
        }
        $columns['uuid'] = $uuid;

        return SyncWrites::insertGetId($entity->table, $columns);
    }

    /** The uuid of another live row of the project with the same unique key, or null. */
    private function duplicateOf(Entity $entity, array $columns, ?int $exceptId): ?string
    {
        foreach ($entity->uniqueKeys as $key) {
            $query = DB::table($entity->table);
            foreach ($key as $column) {
                if (!array_key_exists($column, $columns)) {
                    continue 2;
                }
                $columns[$column] === null ? $query->whereNull($column) : $query->where($column, $columns[$column]);
            }
            if ($exceptId !== null) {
                $query->where('id', '!=', $exceptId);
            }
            $uuid = $query->value('uuid');
            if ($uuid !== null) {
                return $uuid;
            }
        }

        return null;
    }

    /** custom_id taken by another live record: the next free code (README section 5.3). */
    private function normalizeCustomId(Entity $entity, array &$columns, ?int $exceptId): array
    {
        if (!$entity->customIdModel || !array_key_exists('custom_id', $columns)) {
            return [];
        }
        $taken = DB::table($entity->table)->where('project_id', $this->project->id)->where('custom_id', $columns['custom_id'])
            ->when($exceptId !== null, fn ($q) => $q->where('id', '!=', $exceptId))->exists();
        if (!$taken && $columns['custom_id'] !== null && $columns['custom_id'] !== '') {
            return [];
        }
        $columns['custom_id'] = $entity->customIdModel::generateNextCustomId($this->project->id);

        return ['custom_id' => $columns['custom_id']];
    }

    /**
     * pdf_sha256 → the study's own copy of the file in pdf_path. A hash still being uploaded is
     * missingFile; a hash the server never received (PDFs off, or over the limit) is kept
     * without a file (README section 7).
     */
    private function attachPdf(array &$columns, array $fields, ?object $row): void
    {
        if (!array_key_exists('pdf_sha256', $fields)) {
            return;
        }
        $sha = $fields['pdf_sha256'];
        if ($row !== null && $sha === $row->pdf_sha256 && !empty($row->pdf_path) && $row->pdf_hashed_path === $row->pdf_path) {
            return;
        }

        $path = null;
        if ($sha !== null) {
            $path = $this->files->copyForStudy($this->project->id, $sha);
            if ($path === null && $this->files->uploading($this->project->id, $sha)) {
                throw new MappingError('missingFile', "The upload of $sha is not complete yet.");
            }
            if ($path !== null) {
                DB::afterRollBack(fn () => $this->files->deleteQuietly($path));
            }
        }

        $columns['pdf_path'] = $path;
        $columns['pdf_hashed_path'] = $path;
        $columns['md_path'] = null;
        if ($row !== null && !empty($row->pdf_path) && $row->pdf_path !== $path) {
            $old = $row->pdf_path;
            DB::afterCommit(fn () => $this->files->deleteQuietly($old));
        }
    }

    /**
     * An insert of a record the server already has because the contract's own flow created it:
     * the reviewers given to POST /projects, and the project itself, which the desktop pushes as
     * inserts when it links a project (README section 1). Their values are applied.
     */
    private function isOwnCopy(Entity $entity, object $sync): bool
    {
        if ($entity->name === 'project') {
            return (int) $sync->record_id === (int) $this->project->id && ProjectSync::isOwner($this->project, $this->user);
        }
        if ($entity->name === 'reviewer') {
            return DB::table('project_reviewers')->where('id', $sync->record_id)->where('user_id', $this->user->id)->exists();
        }

        return false;
    }

    private function overwrite(Entity $entity, object $sync, array $fields, array $result): array
    {
        $row = DB::table($entity->table)->where('id', $sync->record_id)->first();
        $this->write($entity, (int) $row->id, $this->columnsFor($entity, $fields, $row), null);

        return $result + ['status' => 'accepted', 'rev' => $this->revOf($entity, $sync->uuid)];
    }

    private function revOf(Entity $entity, string $uuid): int
    {
        return (int) DB::table('sync_records')->where('entity', $entity->name)->where('uuid', $uuid)->value('rev');
    }

    /** The record as the server has it now (change.json → record). */
    private function currentRecord(Entity $entity, string $uuid): array
    {
        $sync = DB::table('sync_records')->where('entity', $entity->name)->where('uuid', $uuid)->first();
        $row = $sync->deleted_at === null ? DB::table($entity->table)->where('id', $sync->record_id)->first() : null;

        return $this->mapper->record($entity, $sync, $row);
    }

    // ------------------------------------------------------------------------------------------

    /** Values compare by content: 2 equals 2.0, and JSON objects and lists by their members. */
    public static function same(mixed $a, mixed $b, ?string $type = null): bool
    {
        if ($type === 'timestamp' && is_string($a) && is_string($b)) {
            try {
                return Carbon::parse($a)->utc()->format('Y-m-d H:i:s') === Carbon::parse($b)->utc()->format('Y-m-d H:i:s');
            } catch (Throwable) {
                return $a === $b;
            }
        }
        if (is_int($a) || is_float($a)) {
            return (is_int($b) || is_float($b)) && (float) $a === (float) $b;
        }
        if ($a instanceof stdClass || $b instanceof stdClass) {
            if (!($a instanceof stdClass && $b instanceof stdClass)) {
                return false;
            }
            $va = get_object_vars($a);
            $vb = get_object_vars($b);
            if (count($va) !== count($vb)) {
                return false;
            }
            foreach ($va as $key => $value) {
                if (!array_key_exists($key, $vb) || !self::same($value, $vb[$key])) {
                    return false;
                }
            }

            return true;
        }
        if (is_array($a) || is_array($b)) {
            if (!is_array($a) || !is_array($b) || count($a) !== count($b)) {
                return false;
            }
            foreach (array_values($a) as $i => $value) {
                if (!self::same($value, array_values($b)[$i])) {
                    return false;
                }
            }

            return true;
        }

        return $a === $b;
    }

    /** The request with object members sorted, for the hash of a batch. */
    private static function canonical(mixed $value): mixed
    {
        if ($value instanceof stdClass) {
            $members = get_object_vars($value);
            ksort($members, SORT_STRING);

            return (object) array_map([self::class, 'canonical'], $members);
        }
        if (is_array($value)) {
            return array_map([self::class, 'canonical'], $value);
        }

        return $value;
    }

    /** @return list<string> */
    private static function columnsOf(string $table): array
    {
        return self::$columns[$table] ??= Schema::getColumnListing($table);
    }
}
