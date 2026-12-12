<?php

namespace Tests\Unit\Sync;

use App\Sync\EntityRegistry;
use PHPUnit\Framework\TestCase;
use RecursiveDirectoryIterator;
use RecursiveIteratorIterator;

/**
 * Writes that bypass Eloquent events (query builder, mass updates and deletes) must go through
 * App\Sync\SyncWrites, or a synced project would miss the change (README section 4).
 */
class SyncedWritesGuardTest extends TestCase
{
    private const APP = __DIR__ . '/../../../app';

    /** Writes that are fine without revisions: columns that do not sync. */
    private const ALLOWED = [
        // studies.md_path is local to each side (README section 3)
        'Services/StudyMarkdown.php' => ["->update(['md_path'"],
    ];

    private const WRITE = '->\s*(insert|insertGetId|insertOrIgnore|update|delete|upsert|updateOrInsert|increment|decrement|truncate)\s*\(';

    public function test_no_write_to_a_synced_table_bypasses_sync_writes(): void
    {
        $tables = array_map(fn ($entity) => preg_quote($entity->table, '/'), EntityRegistry::all());
        $models = [];
        foreach (EntityRegistry::all() as $entity) {
            if ($entity->model) {
                $models[] = preg_quote(class_basename($entity->model), '/');
            }
        }

        $start = '/DB::table\(\s*(\'(' . implode('|', $tables) . ')\'|"[^"]*\{\$\w+\}[^"]*")\s*\)'
            . '|\b(' . implode('|', $models) . ')::(where\w*|query)\(/';

        $offenders = [];
        $files = new RecursiveIteratorIterator(new RecursiveDirectoryIterator(self::APP));
        foreach ($files as $file) {
            $path = str_replace('\\', '/', $file->getPathname());
            if (!str_ends_with($path, '.php') || str_contains($path, '/app/Sync/')) {
                continue;
            }
            $relative = substr($path, strpos($path, '/app/') + 5);
            $source = file_get_contents($path);

            preg_match_all($start, $source, $matches, PREG_OFFSET_CAPTURE);
            foreach ($matches[0] as [$text, $offset]) {
                $statement = substr($source, $offset, $this->statementLength($source, $offset));
                if (!preg_match('/' . self::WRITE . '/', $statement)) {
                    continue;
                }
                $before = substr($source, max(0, $offset - 40), min(40, $offset));
                if (preg_match('/SyncWrites::\w+\(\s*$/', $before)) {
                    continue;
                }
                foreach (self::ALLOWED[$relative] ?? [] as $allowed) {
                    if (str_contains($statement, $allowed)) {
                        continue 2;
                    }
                }
                $line = substr_count($source, "\n", 0, $offset) + 1;
                $offenders[] = "$relative:$line " . preg_replace('/\s+/', ' ', substr($statement, 0, 120));
            }
        }

        $this->assertSame([], $offenders, "Wrap these writes with App\\Sync\\SyncWrites:\n" . implode("\n", $offenders));
    }

    /** Length up to the end of the statement, or to the close of an enclosing call. */
    private function statementLength(string $source, int $offset): int
    {
        $depth = 0;
        $quote = null;
        for ($i = $offset, $n = strlen($source); $i < $n; $i++) {
            $c = $source[$i];
            if ($quote !== null) {
                if ($c === '\\') {
                    $i++;
                } elseif ($c === $quote) {
                    $quote = null;
                }
                continue;
            }
            if ($c === "'" || $c === '"') {
                $quote = $c;
            } elseif ($c === '(' || $c === '[') {
                $depth++;
            } elseif ($c === ')' || $c === ']') {
                if (--$depth < 0) {
                    return $i - $offset;
                }
            } elseif ($c === ';' && $depth === 0) {
                return $i - $offset;
            }
        }

        return $n - $offset;
    }
}
