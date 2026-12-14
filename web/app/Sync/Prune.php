<?php

namespace App\Sync;

use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

/**
 * Daily cleanup of the sync tables: tombstones past the kept period (README section 4; cursors
 * older than them get 409 cursorExpired), stored batch responses (section 5.2) and expired
 * uploads (section 7).
 */
class Prune
{
    public function __construct(private Files $files)
    {
    }

    /** @return array{tombstones: int, batches: int, uploads: int} */
    public function run(): array
    {
        $tombstones = 0;
        $before = Carbon::now()->subDays((int) config('sync.tombstone_days'));
        $projects = DB::table('sync_records')->whereNotNull('deleted_at')->where('deleted_at', '<', $before)
            ->distinct()->pluck('project_id');
        foreach ($projects as $projectId) {
            DB::transaction(function () use ($projectId, $before, &$tombstones) {
                $old = DB::table('sync_records')->where('project_id', $projectId)
                    ->whereNotNull('deleted_at')->where('deleted_at', '<', $before);
                $maxRev = (int) (clone $old)->max('rev');
                $tombstones += $old->delete();
                DB::table('projects')->where('id', $projectId)->where('sync_purged_rev', '<', $maxRev)
                    ->update(['sync_purged_rev' => $maxRev]);
            });
        }

        $batches = DB::table('sync_batches')
            ->where('created_at', '<', Carbon::now()->subDays((int) config('sync.batch_days')))
            ->delete();

        $uploads = 0;
        foreach (DB::table('sync_uploads')->where('expires_at', '<', Carbon::now())->get() as $upload) {
            $this->files->discard($upload);
            $uploads++;
        }

        return ['tombstones' => $tombstones, 'batches' => $batches, 'uploads' => $uploads];
    }
}
