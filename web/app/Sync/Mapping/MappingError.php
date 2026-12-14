<?php

namespace App\Sync\Mapping;

use RuntimeException;

/**
 * A pushed change that is refused: the push result has this status (`invalid` or `forbidden`) and
 * code (schemas/api.json → pushResult.code), e.g. invalid + missingReference.
 */
class MappingError extends RuntimeException
{
    public function __construct(
        public readonly string $resultCode,
        string $message,
        public readonly string $status = 'invalid',
    ) {
        parent::__construct($message);
    }

    public static function forbidden(string $code, string $message): self
    {
        return new self($code, $message, 'forbidden');
    }
}
