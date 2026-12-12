<?php

namespace App\Sync;

use Illuminate\Database\Eloquent\Builder as EloquentBuilder;
use Illuminate\Database\Query\Builder;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Str;

/**
 * Writes to synced tables that bypass Eloquent events (query builder, mass updates and deletes,
 * pivot attach/detach). Each method runs the very same write the caller had, then records the
 * revisions of the rows it touched. With the sync off it only runs the write.
 */
final class SyncWrites
{
    /**
     * $query->update($values), recording the updated rows.
     */
    public static function update(Builder|EloquentBuilder $query, array $values): int
    {
        if (!self::on()) {
            return $query->update($values);
        }
        $table = self::table($query);
        $ids = (clone $query)->pluck(self::idColumn($query))->all();
        $count = $query->update($values);
        app(Revisions::class)->changed($table, $ids);

        return $count;
    }

    /**
     * $query->delete(), with the tombstones of the deleted rows and of their cascades.
     */
    public static function delete(Builder|EloquentBuilder $query): int
    {
        if (!self::on()) {
            return $query->delete();
        }
        $table = self::table($query);
        $revisions = app(Revisions::class);
        $pending = $revisions->beforeDelete($table, (clone $query)->pluck(self::idColumn($query))->all());
        $count = $query->delete();
        $revisions->afterDelete($pending);

        return $count;
    }

    /**
     * DB::table($table)->insert($rows) for one row or a list of rows; each row gets a uuid.
     */
    public static function insert(string $table, array $rows): bool
    {
        if (!self::on()) {
            return DB::table($table)->insert($rows);
        }
        $list = array_is_list($rows) ? $rows : [$rows];
        $uuids = [];
        foreach ($list as &$row) {
            $row['uuid'] ??= (string) Str::uuid7();
            $uuids[] = $row['uuid'];
        }
        unset($row);

        $result = DB::table($table)->insert($list);
        app(Revisions::class)->changed($table, DB::table($table)->whereIn('uuid', $uuids)->pluck('id')->all());

        return $result;
    }

    /**
     * DB::table($table)->insertGetId($row), recording the row.
     */
    public static function insertGetId(string $table, array $row): int
    {
        if (self::on()) {
            $row['uuid'] ??= (string) Str::uuid7();
        }
        $id = DB::table($table)->insertGetId($row);
        if (self::on()) {
            app(Revisions::class)->changed($table, [$id]);
        }

        return $id;
    }

    /**
     * DB::table($table)->updateOrInsert($attributes, $values), recording the row.
     */
    public static function updateOrInsert(string $table, array $attributes, array $values = []): bool
    {
        if (!self::on()) {
            return DB::table($table)->updateOrInsert($attributes, $values);
        }
        $exists = DB::table($table)->where($attributes)->exists();
        if (!$exists) {
            $values['uuid'] ??= (string) Str::uuid7();
        }
        $result = DB::table($table)->updateOrInsert($attributes, $values);
        app(Revisions::class)->changed($table, DB::table($table)->where($attributes)->pluck('id')->all());

        return $result;
    }

    /**
     * DB::table($table)->upsert($rows, $uniqueBy, $update), recording the rows.
     */
    public static function upsert(string $table, array $rows, array|string $uniqueBy, ?array $update = null): int
    {
        if (!self::on()) {
            return DB::table($table)->upsert($rows, $uniqueBy, $update);
        }
        $uniqueBy = (array) $uniqueBy;
        $update ??= array_values(array_diff(array_keys(reset($rows)), $uniqueBy));
        // New rows get a uuid; existing rows keep theirs (uuid is never in the update list)
        foreach ($rows as &$row) {
            $row['uuid'] ??= (string) Str::uuid7();
        }
        unset($row);
        $update = array_values(array_diff($update, ['uuid']));

        $count = DB::table($table)->upsert($rows, $uniqueBy, $update);

        $query = DB::table($table)->where(function ($q) use ($rows, $uniqueBy) {
            foreach ($rows as $row) {
                $q->orWhere(fn ($w) => $w->where(array_intersect_key($row, array_flip($uniqueBy))));
            }
        });
        app(Revisions::class)->changed($table, $query->pluck('id')->all());

        return $count;
    }

    private static function on(): bool
    {
        return app(Revisions::class)->enabled();
    }

    private static function table(Builder|EloquentBuilder $query): string
    {
        $from = $query instanceof EloquentBuilder ? $query->getModel()->getTable() : $query->from;

        // "table as alias" → table
        return trim(preg_split('/\s+as\s+/i', (string) $from)[0]);
    }

    private static function idColumn(Builder|EloquentBuilder $query): string
    {
        $from = $query instanceof EloquentBuilder ? $query->getModel()->getTable() : (string) $query->from;
        $parts = preg_split('/\s+as\s+/i', $from);

        return trim(end($parts)) . '.id';
    }
}
