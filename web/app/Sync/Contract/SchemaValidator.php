<?php

namespace App\Sync\Contract;

use Opis\JsonSchema\Errors\ErrorFormatter;
use Opis\JsonSchema\Validator;

/**
 * Validates data against the sync contract's JSON Schemas (sync-api/schemas, draft 2020-12).
 *
 * The schemas are loaded from the local files by their $id prefix. Their domain
 * (sync-api.alr.invalid) does not exist on purpose: nothing is ever fetched from the network.
 */
class SchemaValidator
{
    public const ID_PREFIX = 'https://sync-api.alr.invalid/v1/schemas/';

    private Validator $validator;

    public function __construct(?string $schemaDir = null)
    {
        // The contract is at the monorepo root, next to web/; the Docker image has it inside the app.
        $schemaDir ??= is_dir(base_path('../sync-api'))
            ? base_path('../sync-api/schemas')
            : base_path('sync-api/schemas');

        $this->validator = new Validator();
        $this->validator->setMaxErrors(10);
        $this->validator->resolver()->registerPrefix(self::ID_PREFIX, rtrim($schemaDir, '/\\') . DIRECTORY_SEPARATOR);
    }

    /**
     * Errors of $data against $schema, empty when it is valid.
     *
     * @param mixed  $data   Decoded JSON with objects as stdClass (json_decode without assoc), or arrays (converted).
     * @param string $schema A reference relative to the schemas folder, e.g. "api.json#/$defs/meta".
     * @return list<string>
     */
    public function errors(mixed $data, string $schema): array
    {
        $result = $this->validator->validate(self::toJsonValue($data), self::ID_PREFIX . $schema);

        if ($result->isValid()) {
            return [];
        }

        $messages = [];
        foreach ((new ErrorFormatter())->format($result->error(), true) as $pointer => $errors) {
            foreach ($errors as $error) {
                $messages[] = ($pointer === '' ? '/' : $pointer) . ': ' . $error;
            }
        }

        return $messages;
    }

    public function isValid(mixed $data, string $schema): bool
    {
        return $this->errors($data, $schema) === [];
    }

    /**
     * PHP arrays are ambiguous (an empty array is a JSON list or an object). Data built in PHP is
     * converted through a JSON round trip, which keeps lists as lists and maps as objects; an empty
     * PHP array becomes a list, so callers that need `{}` must use a stdClass.
     */
    public static function toJsonValue(mixed $data): mixed
    {
        if (is_array($data)) {
            return json_decode(json_encode($data, JSON_PRESERVE_ZERO_FRACTION | JSON_THROW_ON_ERROR), false, 512, JSON_THROW_ON_ERROR);
        }

        return $data;
    }
}
