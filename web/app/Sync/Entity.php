<?php

namespace App\Sync;

/**
 * One synced entity of the contract (sync-api/entities.json) and how the web stores it.
 *
 * Field types (contract field => [web column, type, option]):
 *   text, int, float, bool, date, timestamp, json
 *   status    0, 1 or null (tinyint in the web)
 *   ref       a reference: the web stores the id, the contract the uuid (option: entity)
 *   reviewer  a user id in the web, a reviewer uuid in the contract
 *   kind      run kind (`Human` ↔ human, `AI OpenRouter` ↔ openRouter, `AI Local` ↔ ollama)
 *   evidence  JSON keyed by the id of a field/question in the web, by its uuid in the contract (option: entity)
 *   userUuid  reviewer.user_uuid: users.uuid of user_id, written only by the server
 * Two pairs are special and handled by the mapper: model_id/model_name (ai_model_id), and
 * phase/screening_uuid of the screening criteria (initial_screening_id or final_screening_id).
 */
final class Entity
{
    /**
     * @param array<string, array{0: string, 1: string, 2?: string}> $fields
     * @param array{0: string, 1: string}|null $projectVia  [column, table]: the table whose project_id is the record's,
     *                                                     joined on table.id = column; null when the table has project_id
     * @param list<list<string>> $uniqueKeys  web columns of each unique index (besides id and uuid)
     * @param array<string, mixed> $where    fixed conditions on the web table (e.g. templates of a project)
     * @param array{run: string, column: string}|array{phase: true}|null $run  for writer=run: how to find the run
     */
    public function __construct(
        public readonly string $name,
        public readonly int $order,
        public readonly string $table,
        public readonly string $writer,
        public readonly array $fields,
        public readonly ?array $projectVia = null,
        public readonly array $uniqueKeys = [],
        public readonly array $where = [],
        public readonly ?string $model = null,
        public readonly ?array $run = null,
        public readonly ?string $customIdModel = null,
    ) {
    }

    public function hasCustomId(): bool
    {
        return isset($this->fields['custom_id']);
    }

    public function isRun(): bool
    {
        return in_array($this->name, ['initial_screening', 'final_screening', 'extraction', 'quality_assessment'], true);
    }

    /** Fields whose values can be large and are left out of a pull with omit=aiIo. */
    public function aiIoFields(): array
    {
        return array_values(array_intersect(['input_ai', 'output_ai'], array_keys($this->fields)));
    }

    /** @return array<string, string> contract field => referenced entity, for the uuid references */
    public function references(): array
    {
        $refs = [];
        foreach ($this->fields as $field => $spec) {
            if ($spec[1] === 'ref') {
                $refs[$field] = $spec[2];
            }
        }

        return $refs;
    }
}
