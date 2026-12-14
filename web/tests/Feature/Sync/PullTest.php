<?php

namespace Tests\Feature\Sync;

use App\Models\Project;
use App\Models\Study;
use App\Models\Template;
use App\Models\User;
use App\Sync\Prune;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

/**
 * GET /projects/{uuid}/changes (README section 4): clone, incremental pull, tombstones, the
 * cursor across pages and its expiry, omit=aiIo, and GET /records.
 */
class PullTest extends SyncApiTestCase
{
    private User $ana;
    private Project $project;

    protected function setUp(): void
    {
        parent::setUp();
        $this->ana = $this->makeUser('Ana Souza');
        $this->project = $this->makeProject($this->ana);
        $this->asDesktop($this->ana);
    }

    public function test_the_clone_brings_every_live_record_and_no_tombstones(): void
    {
        $kept = $this->makeStudy($this->project, ['name' => 'Kept', 'status_selecao_inicial' => true]);
        $gone = $this->makeStudy($this->project, ['name' => 'Gone']);
        $this->makeCriterion($this->project);
        Template::create(['user_id' => $this->ana->id, 'name' => 'Global', 'template' => 'x', 'type' => 'initial']);
        $this->activate($this->project);
        $gone->delete();

        $response = $this->pull($this->project)->assertOk();

        $changes = collect($response->json('changes'));
        $this->assertFalse($response->json('hasMore'));
        $this->assertSame('r' . $this->projectRev($this->project), $response->json('cursor'));
        $this->assertFalse($changes->contains('deleted', true));
        $this->assertFalse($changes->contains('uuid', $gone->uuid));
        $this->assertSame(['inclusion_criterion', 'project', 'reviewer', 'study'], $changes->pluck('entity')->unique()->sort()->values()->all());
        $study = $changes->firstWhere('uuid', $kept->uuid);
        $this->assertSame('Kept', $study['fields']['name']);
        $this->assertSame(1, $study['fields']['initial_status']);
        $this->assertNull($study['fields']['final_status']);
        // Revision order
        $revs = $changes->pluck('rev')->all();
        $sorted = $revs;
        sort($sorted);
        $this->assertSame($sorted, $revs);
    }

    public function test_an_incremental_pull_brings_changes_and_tombstones_after_the_cursor(): void
    {
        $study = $this->makeStudy($this->project);
        $other = $this->makeStudy($this->project);
        $cursor = $this->pull($this->project)->json('cursor');

        $study->update(['name' => 'Renamed']);
        $study->update(['notes' => 'Twice']);
        $other->delete();

        $response = $this->pull($this->project, $cursor)->assertOk();

        $changes = collect($response->json('changes'));
        $this->assertCount(2, $changes); // one entry per record, its current state
        $current = $changes->firstWhere('uuid', $study->uuid)['fields'];
        $this->assertSame('Renamed', $current['name']);
        $this->assertSame('Twice', $current['notes']);
        $tombstone = $changes->firstWhere('uuid', $other->uuid);
        $this->assertTrue($tombstone['deleted']);
        $this->assertArrayHasKey('deletedAt', $tombstone);

        // Nothing new: same cursor, no changes
        $again = $this->pull($this->project, $response->json('cursor'))->assertOk();
        $this->assertSame([], $again->json('changes'));
        $this->assertSame($response->json('cursor'), $again->json('cursor'));
    }

    public function test_a_record_changed_during_the_pagination_comes_again_on_a_later_page(): void
    {
        $studies = collect(range(1, 5))->map(fn () => $this->makeStudy($this->project));
        $this->activate($this->project);

        $first = $this->pull($this->project, null, ['limit' => 3])->assertOk();
        $this->assertTrue($first->json('hasMore'));
        $this->assertStringStartsWith('c', $first->json('cursor'));
        $seen = collect($first->json('changes'))->pluck('uuid');

        // A record of the first page changes before the next page
        $changed = $studies->first(fn (Study $s) => $seen->contains($s->uuid));
        $changed->update(['name' => 'Changed meanwhile']);
        // And one not served yet is deleted: the clone must not serve it
        $deleted = $studies->first(fn (Study $s) => !$seen->contains($s->uuid));
        $deleted->delete();

        $cursor = $first->json('cursor');
        $later = collect();
        do {
            $page = $this->pull($this->project, $cursor, ['limit' => 3])->assertOk();
            $later = $later->merge($page->json('changes'));
            $cursor = $page->json('cursor');
        } while ($page->json('hasMore'));

        $this->assertStringStartsWith('r', $cursor);
        $again = $later->firstWhere('uuid', $changed->uuid);
        $this->assertSame('Changed meanwhile', $again['fields']['name']);
        $this->assertTrue($later->firstWhere('uuid', $deleted->uuid)['deleted'] ?? false);
        $all = $seen->merge($later->pluck('uuid'));
        foreach ($studies as $study) {
            $this->assertTrue($all->contains($study->uuid));
        }
    }

    public function test_a_cursor_older_than_the_kept_tombstones_expires(): void
    {
        $study = $this->makeStudy($this->project);
        $cursor = $this->pull($this->project)->json('cursor');
        $study->delete();
        DB::table('sync_records')->whereNotNull('deleted_at')->update(['deleted_at' => Carbon::now()->subDays(181)]);

        $counts = app(Prune::class)->run();

        $this->assertSame(1, $counts['tombstones']);
        $this->assertProblem($this->pull($this->project, $cursor), 409, 'cursorExpired');
        $this->assertProblem($this->pull($this->project, 'not-a-cursor'), 422, 'invalidRequest');
        $this->pull($this->project)->assertOk(); // the clone still works
    }

    public function test_omit_ai_io_leaves_out_the_large_fields_and_records_serves_them(): void
    {
        $study = $this->makeStudy($this->project);
        $screening = $this->makeScreening($this->project, $this->ana, ['tipo' => 'AI OpenRouter']);
        DB::table('initial_screening_study')->insert([
            'initial_screening_id' => $screening->id, 'study_id' => $study->id, 'status' => 1,
            'input_ai' => 'prompt', 'output_ai' => '{"decision": "include"}', 'cost' => 0.0012,
        ]);
        $this->activate($this->project);

        $changes = collect($this->pull($this->project, null, ['omit' => 'aiIo'])->json('changes'));
        $result = $changes->firstWhere('entity', 'initial_screening_study');
        $this->assertSame(['input_ai', 'output_ai'], $result['omitted']);
        $this->assertArrayNotHasKey('input_ai', $result['fields']);
        $this->assertSame('server', $changes->firstWhere('entity', 'initial_screening')['fields']['executor']);

        $record = $this->getJson($this->syncUrl("/projects/{$this->project->uuid}/records/initial_screening_study/{$result['uuid']}"));
        $record->assertOk()->assertJsonPath('fields.input_ai', 'prompt');
        $this->assertMatchesSchema($record, 'change.json#/$defs/record');
        $this->assertProblem($this->getJson($this->syncUrl("/projects/{$this->project->uuid}/records/study/" . self::uuid())), 404, 'notFound');
    }

    public function test_changes_of_the_web_get_revisions_seen_by_the_pull(): void
    {
        $cursor = $this->pull($this->project)->json('cursor');
        // The web changes the project through the query builder (wrapped) and Eloquent
        $study = $this->makeStudy($this->project);
        \App\Sync\SyncWrites::update(DB::table('studies')->where('id', $study->id), ['status_selecao_final' => 0]);

        $changes = collect($this->pull($this->project, $cursor)->json('changes'));
        $this->assertSame(0, $changes->firstWhere('uuid', $study->uuid)['fields']['final_status']);
    }
}
