<?php

namespace App\Sync\Mapping;

use App\Models\AvailableModel;
use App\Sync\Entity;
use App\Sync\EntityRegistry;
use App\Sync\Files;
use App\Sync\Revisions;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;
use stdClass;

/**
 * Translates between the rows of the web tables and the records of the contract, for one project
 * (sync-api/README.md, sections 3 and 9): web column names, ids ↔ uuids, users ↔ reviewers, run
 * kinds, evidence keys, the AI model, and the value formats.
 */
class RecordMapper
{
    public const KINDS = ['Human' => 'human', 'AI OpenRouter' => 'openRouter', 'AI Local' => 'ollama'];

    /** @var array<string, array<int, string>> entity => [id => uuid] */
    private array $uuids = [];

    /** @var array<int, string>|null user id => reviewer uuid */
    private ?array $reviewerOfUser = null;

    /** @var array<string, object>|null reviewer uuid => row */
    private ?array $reviewers = null;

    /** @var array<int, string> user id => users.uuid */
    private array $userUuids = [];

    /** @var array<int, ?object> available model id => row */
    private array $models = [];

    public function __construct(public readonly int $projectId, private Revisions $revisions)
    {
    }

    // ------------------------------------------------------------------------------------------
    // Web → contract

    /** Loads in bulk what the rows of an entity refer to. */
    public function prime(Entity $entity, iterable $rows): void
    {
        $wanted = [];
        $models = [];
        $users = [];
        foreach ($rows as $row) {
            foreach ($entity->fields as $field => $spec) {
                [$column, $type] = $spec;
                if ($type === 'ref' && $row->{$column} !== null) {
                    $wanted[$spec[2]][] = (int) $row->{$column};
                } elseif ($type === 'evidence' && $row->{$column}) {
                    foreach (array_keys((array) json_decode($row->{$column}, true)) as $id) {
                        $wanted[$spec[2]][] = (int) $id;
                    }
                } elseif ($type === 'model' && $row->{$column} !== null) {
                    $models[] = (int) $row->{$column};
                } elseif ($type === 'userUuid' && $row->{$column} !== null) {
                    $users[] = (int) $row->{$column};
                } elseif ($type === 'phase') {
                    if ($row->initial_screening_id !== null) {
                        $wanted['initial_screening'][] = (int) $row->initial_screening_id;
                    }
                    if ($row->final_screening_id !== null) {
                        $wanted['final_screening'][] = (int) $row->final_screening_id;
                    }
                }
            }
        }

        foreach ($wanted as $target => $ids) {
            $missing = array_diff(array_unique($ids), array_keys($this->uuids[$target] ?? []));
            if ($missing) {
                $table = EntityRegistry::get($target)->table;
                foreach (DB::table($table)->whereIn('id', $missing)->pluck('uuid', 'id') as $id => $uuid) {
                    $this->uuids[$target][(int) $id] = $uuid;
                }
            }
        }
        $missing = array_diff(array_unique($models), array_keys($this->models));
        if ($missing) {
            foreach (DB::table('available_models')->whereIn('id', $missing)->get(['id', 'model_id', 'name']) as $model) {
                $this->models[(int) $model->id] = $model;
            }
        }
        $missing = array_diff(array_unique($users), array_keys($this->userUuids));
        if ($missing) {
            foreach (DB::table('users')->whereIn('id', $missing)->pluck('uuid', 'id') as $id => $uuid) {
                $this->userUuids[(int) $id] = $uuid;
            }
        }
    }

    /**
     * The contract fields of a row.
     *
     * @return array{0: array<string, mixed>, 1: list<string>} [fields, omitted]
     */
    public function fields(Entity $entity, object $row, bool $omitAiIo = false): array
    {
        $this->prime($entity, [$row]);
        if ($entity->name === 'study') {
            app(Files::class)->ensureStudyHash($row);
        }
        $omit = $omitAiIo ? $entity->aiIoFields() : [];

        $fields = [];
        foreach ($entity->fields as $field => $spec) {
            if (in_array($field, $omit, true)) {
                continue;
            }
            $fields[$field] = $this->toContract($entity, $field, $spec, $row);
        }

        return [$fields, $omit];
    }

    /**
     * A record of the contract (change.json → record) from its sync_records row and its web row
     * (null for a tombstone).
     */
    public function record(Entity $entity, object $sync, ?object $row, bool $omitAiIo = false): array
    {
        $record = [
            'entity' => $entity->name,
            'uuid' => $sync->uuid,
            'rev' => (int) $sync->rev,
            'createdAt' => self::instant($sync->created_at),
            'updatedAt' => self::instant($sync->updated_at),
            'updatedBy' => $sync->updated_by,
            'deleted' => $sync->deleted_at !== null || $row === null,
        ];

        if ($record['deleted']) {
            $record['deletedAt'] = self::instant($sync->deleted_at ?? $sync->updated_at);

            return $record;
        }

        [$fields, $omitted] = $this->fields($entity, $row, $omitAiIo);
        $record['fields'] = (object) $fields;
        if ($omitted) {
            $record['omitted'] = $omitted;
        }

        return $record;
    }

    private function toContract(Entity $entity, string $field, array $spec, object $row): mixed
    {
        [$column, $type] = $spec;

        return match ($type) {
            'phase' => $this->phase($field, $row),
            'model' => $this->modelField($field, $row->{$column}),
            default => $this->value($type, $row->{$column}, $spec[2] ?? null),
        };
    }

    private function value(string $type, mixed $value, ?string $option): mixed
    {
        if ($value === null) {
            return $type === 'bool' ? false : null;
        }

        return match ($type) {
            'text' => (string) $value,
            'int' => (int) $value,
            'float' => (float) $value,
            'bool' => (bool) $value,
            'status' => (int) (bool) $value,
            'date' => substr((string) $value, 0, 10),
            'timestamp' => Carbon::parse($value, 'UTC')->utc()->format('Y-m-d\TH:i:s\Z'),
            'json' => self::decodeJson($value),
            'ref' => $this->uuids[$option][(int) $value] ?? null,
            'reviewer' => $this->reviewerUuidOfUser((int) $value),
            'kind' => self::KINDS[$value] ?? null,
            'evidence' => $this->evidenceToContract($value, $option),
            'userUuid' => $this->userUuids[(int) $value] ?? null,
        };
    }

    private function phase(string $field, object $row): ?string
    {
        $initial = $row->initial_screening_id !== null;
        if ($field === 'phase') {
            return $initial ? 'initial' : 'final';
        }

        return $initial
            ? ($this->uuids['initial_screening'][(int) $row->initial_screening_id] ?? null)
            : ($this->uuids['final_screening'][(int) $row->final_screening_id] ?? null);
    }

    private function modelField(string $field, mixed $modelId): ?string
    {
        $model = $modelId !== null ? ($this->models[(int) $modelId] ?? null) : null;
        if (!$model) {
            return null;
        }

        return $field === 'model_id' ? $model->model_id : $model->name;
    }

    private function evidenceToContract(mixed $value, string $target): ?object
    {
        $decoded = json_decode((string) $value, true);
        if (!is_array($decoded) || $decoded === []) {
            return null;
        }

        $evidence = new stdClass();
        foreach ($decoded as $id => $quotes) {
            $uuid = $this->uuids[$target][(int) $id] ?? null;
            if ($uuid === null || !is_array($quotes)) {
                continue; // the field or question no longer exists
            }
            $evidence->{$uuid} = array_values(array_map(
                fn ($quote) => mb_substr((string) $quote, 0, 600),
                array_slice(array_filter($quotes, 'is_string'), 0, 5)
            ));
        }

        return (array) $evidence === [] ? null : $evidence;
    }

    private function reviewerUuidOfUser(int $userId): ?string
    {
        $this->loadReviewers();
        if (!isset($this->reviewerOfUser[$userId])) {
            $reviewer = $this->revisions->reviewerFor($this->projectId, $userId);
            $this->reviewers[$reviewer->uuid] = (object) $reviewer->getAttributes();
            $this->reviewerOfUser[$userId] = $reviewer->uuid;
        }

        return $this->reviewerOfUser[$userId];
    }

    // ------------------------------------------------------------------------------------------
    // Contract → web

    /**
     * The web column values (raw, as the database stores them) for pushed contract fields.
     *
     * @param array<string, mixed> $fields contract fields (already valid against the schema)
     * @param int|null $responsibleUserId runs: the responsible account, whose available models resolve model_id
     * @param string|null $kind runs: the contract kind after the change (human, openRouter, ollama)
     * @return array<string, mixed> column => value
     */
    public function columns(Entity $entity, array $fields, ?int $responsibleUserId = null, ?string $kind = null): array
    {
        $columns = [];
        foreach ($fields as $field => $value) {
            $spec = $entity->fields[$field] ?? null;
            if ($spec === null) {
                continue;
            }
            [$column, $type] = $spec;

            switch ($type) {
                case 'userUuid':
                    break; // only the server writes it (/reviewers/claim)
                case 'phase':
                    break; // below, with the pair
                case 'model':
                    break; // below, with the pair
                default:
                    $columns[$column] = $this->fromContract($type, $value, $spec[2] ?? null, $field);
            }
        }

        $phasePair = ($entity->fields['phase'][1] ?? null) === 'phase';
        if ($phasePair && (array_key_exists('phase', $fields) || array_key_exists('screening_uuid', $fields))) {
            if (!array_key_exists('phase', $fields) || !array_key_exists('screening_uuid', $fields)) {
                throw new MappingError('schema', 'phase and screening_uuid change together.');
            }
            $target = $fields['phase'] === 'initial' ? 'initial_screening' : 'final_screening';
            $id = $this->idOf($target, $fields['screening_uuid'], 'screening_uuid');
            $columns['initial_screening_id'] = $target === 'initial_screening' ? $id : null;
            $columns['final_screening_id'] = $target === 'final_screening' ? $id : null;
        }

        $modelPair = ($entity->fields['model_id'][1] ?? null) === 'model';
        if ($modelPair && (array_key_exists('model_id', $fields) || array_key_exists('model_name', $fields))) {
            $columns['ai_model_id'] = $this->resolveModel($fields['model_id'] ?? null, $fields['model_name'] ?? null, $responsibleUserId, $kind);
        }

        return $columns;
    }

    private function fromContract(string $type, mixed $value, ?string $option, string $field): mixed
    {
        if ($value === null) {
            return null;
        }

        return match ($type) {
            'text' => (string) $value,
            'int' => (int) $value,
            'float' => (float) $value,
            'bool' => $value ? 1 : 0,
            'status' => (int) $value,
            'date' => (string) $value,
            'timestamp' => Carbon::parse((string) $value)->utc()->format('Y-m-d H:i:s'),
            'json' => json_encode($value, JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRESERVE_ZERO_FRACTION),
            'ref' => $this->idOf($option, (string) $value, $field),
            'reviewer' => $this->userOfReviewer((string) $value, $field),
            'kind' => array_search($value, self::KINDS, true) ?: throw new MappingError('schema', "Unknown kind $value."),
            'evidence' => $this->evidenceFromContract($value, $option),
        };
    }

    /** The id of a live record of the project; missingReference when there is none. */
    public function idOf(string $entity, string $uuid, string $field = ''): int
    {
        $id = DB::table('sync_records')
            ->where('project_id', $this->projectId)
            ->where('entity', $entity)
            ->where('uuid', $uuid)
            ->whereNull('deleted_at')
            ->value('record_id');

        if ($id === null) {
            throw new MappingError('missingReference', trim("$field: no $entity $uuid in this project."));
        }
        $this->uuids[$entity][(int) $id] = $uuid;

        return (int) $id;
    }

    /** The account of a reviewer; missingReference when the reviewer is unknown or has no account. */
    public function userOfReviewer(string $uuid, string $field = 'reviewer'): int
    {
        $reviewer = $this->reviewer($uuid);
        if (!$reviewer) {
            throw new MappingError('missingReference', "$field: no reviewer $uuid in this project.");
        }
        if ($reviewer->user_id === null) {
            throw new MappingError('missingReference', "$field: the reviewer {$reviewer->name} is not linked to a web account yet (/reviewers/claim).");
        }

        return (int) $reviewer->user_id;
    }

    public function reviewer(string $uuid): ?object
    {
        $this->loadReviewers();
        if (!isset($this->reviewers[$uuid])) {
            $row = DB::table('project_reviewers')->where('project_id', $this->projectId)->where('uuid', $uuid)->first();
            if (!$row) {
                return null;
            }
            $this->reviewers[$uuid] = $row;
        }

        return $this->reviewers[$uuid];
    }

    private function evidenceFromContract(mixed $value, string $target): ?string
    {
        $byId = [];
        foreach ((array) $value as $uuid => $quotes) {
            $byId[$this->idOf($target, (string) $uuid, 'evidence')] = array_values((array) $quotes);
        }

        return $byId === [] ? null : json_encode($byId, JSON_UNESCAPED_UNICODE);
    }

    /**
     * model_id/model_name → ai_model_id: the model in the responsible person's available models,
     * created from the name when missing (README section 3).
     */
    private function resolveModel(?string $modelId, ?string $modelName, ?int $userId, ?string $kind): ?int
    {
        if ($modelId === null || $userId === null) {
            return null;
        }

        $model = AvailableModel::firstOrCreate(
            ['user_id' => $userId, 'model_id' => $modelId, 'type' => $kind === 'ollama' ? 'local' : 'openrouter'],
            ['name' => $modelName ?? $modelId, 'model_json' => new stdClass()]
        );

        return $model->id;
    }

    private function loadReviewers(): void
    {
        if ($this->reviewers !== null) {
            return;
        }
        $this->reviewers = [];
        $this->reviewerOfUser = [];
        foreach (DB::table('project_reviewers')->where('project_id', $this->projectId)->orderBy('id')->get() as $row) {
            $this->reviewers[$row->uuid] = $row;
            if ($row->user_id !== null && !isset($this->reviewerOfUser[(int) $row->user_id])) {
                $this->reviewerOfUser[(int) $row->user_id] = $row->uuid;
            }
        }
    }

    // ------------------------------------------------------------------------------------------

    public static function instant(?string $value): ?string
    {
        if ($value === null) {
            return null;
        }

        return Carbon::parse($value, 'UTC')->utc()->format('Y-m-d\TH:i:s.v\Z');
    }

    private static function decodeJson(mixed $value): mixed
    {
        if (!is_string($value)) {
            return $value;
        }
        $decoded = json_decode($value, false);

        return is_array($decoded) || is_object($decoded) ? $decoded : null;
    }
}
