<?php

namespace App\Sync;

/**
 * The executor of a run (sync-api/README.md, section 2): `server` when the web queue processes
 * it, `client:<installation uuid>` when a desktop does, null for a human run. Only the executor
 * writes the per-study results, so nobody processes (or pays for) a study twice.
 *
 * Runs saved by the web keep working as before: an AI run without an executor is processed by
 * the web, and a human run has none.
 */
trait HasExecutor
{
    public static function bootHasExecutor(): void
    {
        static::saving(function ($run) {
            $kind = $run->getAttribute($run->executorKindColumn());
            if ($kind === 'Human') {
                $run->executor = null;
            } elseif (empty($run->executor)) {
                $run->executor = 'server';
            }
        });
    }

    /** The column with the run kind (`Human`, `AI OpenRouter`, `AI Local`). */
    public function executorKindColumn(): string
    {
        return 'tipo';
    }

    /** A desktop processes this run: the web queue must leave it alone. */
    public function processedByClient(): bool
    {
        return str_starts_with((string) $this->executor, 'client:');
    }
}
