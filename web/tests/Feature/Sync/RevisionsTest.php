<?php

namespace Tests\Feature\Sync;

use App\Models\ProjectReviewer;
use App\Models\SearchString;
use App\Models\Study;
use App\Sync\Revisions;
use App\Sync\SyncWrites;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Queue;
use Tests\TestCase;

/**
 * The revision counter, the envelope rows and the tombstones (README section 4), for changes
 * made by the web through Eloquent and through the query builder.
 */
class RevisionsTest extends TestCase
{
    use RefreshDatabase;
    use SyncFixtures;

    protected function setUp(): void
    {
        parent::setUp();
        Queue::fake();
        config(['sync.enabled' => true]);
    }

    public function test_nothing_is_recorded_while_the_sync_is_off(): void
    {
        config(['sync.enabled' => false]);
        $owner = $this->makeUser();
        $project = $this->makeProject($owner);
        app(Revisions::class)->initialize($project);
        $study = $this->makeStudy($project);

        $this->assertSame(0, DB::table('sync_records')->count());
        $this->assertSame(0, (int) $study->fresh()->rev);
        $this->assertNotNull($study->uuid, 'records still get a uuid');
    }

    public function test_a_project_that_never_synced_records_nothing(): void
    {
        $project = $this->makeProject($this->makeUser());
        $study = $this->makeStudy($project);
        $study->update(['name' => 'Renamed']);
        $study->delete();

        $this->assertNull($this->projectRev($project));
        $this->assertSame(0, DB::table('sync_records')->count());
    }

    public function test_initialize_indexes_every_record_and_creates_the_reviewers(): void
    {
        $owner = $this->makeUser('Ana Souza');
        $collaborator = $this->makeUser('Bruno Lima');
        $project = $this->makeProject($owner);
        $this->addCollaborator($project, $collaborator);
        $study = $this->makeStudy($project);
        $criterion = $this->makeCriterion($project);
        $screening = $this->makeScreening($project, $collaborator);
        DB::table('study_inclusion_criteria')->insert(['study_id' => $study->id, 'inclusion_criteria_id' => $criterion->id, 'type' => 'initial']);

        app(Revisions::class)->initialize($project);

        $reviewers = ProjectReviewer::where('project_id', $project->id)->orderBy('id')->get();
        $this->assertSame([$owner->id, $collaborator->id], $reviewers->pluck('user_id')->all());
        $this->assertSame('AS', $reviewers[0]->initials);

        // project, study, criterion, screening, the criterion of the study and two reviewers
        $this->assertSame(7, DB::table('sync_records')->where('project_id', $project->id)->count());
        $this->assertSame(7, $this->projectRev($project));
        $pivot = DB::table('study_inclusion_criteria')->first();
        $this->assertNotNull($pivot->uuid, 'rows inserted by the query builder get a uuid');
        $this->assertGreaterThan(0, (int) $pivot->rev);
        $this->assertSame((int) $study->fresh()->rev, (int) $this->syncRecord('study', $study->uuid)->rev);
        $this->assertSame((int) $screening->fresh()->rev, (int) $this->syncRecord('initial_screening', $screening->uuid)->rev);

        // A second call changes nothing
        app(Revisions::class)->initialize($project);
        $this->assertSame(7, $this->projectRev($project));
    }

    public function test_every_change_takes_the_next_revision_and_records_who_made_it(): void
    {
        $owner = $this->makeUser();
        $project = $this->makeProject($owner);
        $study = $this->makeStudy($project);
        app(Revisions::class)->initialize($project);
        $before = $this->projectRev($project);

        $this->actingAs($owner);
        $study->update(['name' => 'Renamed']);

        $this->assertSame($before + 1, $this->projectRev($project));
        $this->assertSame($before + 1, (int) $study->fresh()->rev);
        $record = $this->syncRecord('study', $study->uuid);
        $this->assertSame($before + 1, (int) $record->rev);
        $ownerReviewer = ProjectReviewer::where('project_id', $project->id)->where('user_id', $owner->id)->first();
        $this->assertSame($ownerReviewer->uuid, $record->updated_by);
    }

    public function test_a_save_without_changes_takes_no_revision(): void
    {
        $project = $this->makeProject($this->makeUser());
        $study = $this->makeStudy($project);
        app(Revisions::class)->initialize($project);
        $before = $this->projectRev($project);

        $study->fresh()->save();

        $this->assertSame($before, $this->projectRev($project));
    }

    public function test_query_builder_writes_through_sync_writes_take_revisions(): void
    {
        $owner = $this->makeUser();
        $project = $this->makeProject($owner);
        $study = $this->makeStudy($project);
        $screening = $this->makeScreening($project, $owner);
        app(Revisions::class)->initialize($project);

        SyncWrites::insert('initial_screening_study', ['initial_screening_id' => $screening->id, 'study_id' => $study->id, 'status' => 1]);
        $row = DB::table('initial_screening_study')->first();
        $this->assertNotNull($row->uuid);
        $insertRev = (int) $row->rev;
        $this->assertSame($insertRev, (int) $this->syncRecord('initial_screening_study', $row->uuid)->rev);

        SyncWrites::update(DB::table('initial_screening_study')->where('study_id', $study->id), ['status' => 0]);
        $this->assertGreaterThan($insertRev, (int) DB::table('initial_screening_study')->value('rev'));

        SyncWrites::updateOrInsert('initial_screening_study', ['initial_screening_id' => $screening->id, 'study_id' => $study->id], ['status' => 1]);
        $this->assertSame(1, DB::table('initial_screening_study')->count());
        $this->assertSame($this->projectRev($project), (int) DB::table('initial_screening_study')->value('rev'));

        SyncWrites::update(Study::where('id', $study->id), ['status_selecao_inicial' => true]);
        $this->assertSame($this->projectRev($project), (int) $study->fresh()->rev);
    }

    public function test_a_delete_leaves_tombstones_for_the_record_and_its_cascade(): void
    {
        $owner = $this->makeUser();
        $project = $this->makeProject($owner);
        $study = $this->makeStudy($project);
        $other = $this->makeStudy($project);
        $criterion = $this->makeCriterion($project);
        $screening = $this->makeScreening($project, $owner);
        SyncWrites::insert('study_inclusion_criteria', ['study_id' => $study->id, 'inclusion_criteria_id' => $criterion->id, 'type' => 'initial']);
        SyncWrites::insert('initial_screening_study', ['initial_screening_id' => $screening->id, 'study_id' => $study->id, 'status' => 1]);
        SyncWrites::insert('initial_screening_study', ['initial_screening_id' => $screening->id, 'study_id' => $other->id, 'status' => 0]);
        app(Revisions::class)->initialize($project);
        $pivotUuid = DB::table('study_inclusion_criteria')->value('uuid');
        $resultUuid = DB::table('initial_screening_study')->where('study_id', $study->id)->value('uuid');
        $before = $this->projectRev($project);

        $study->delete();

        foreach ([['study', $study->uuid], ['study_inclusion_criterion', $pivotUuid], ['initial_screening_study', $resultUuid]] as [$entity, $uuid]) {
            $tombstone = $this->syncRecord($entity, $uuid);
            $this->assertNotNull($tombstone->deleted_at, "$entity has a tombstone");
            $this->assertNull($tombstone->record_id);
            $this->assertGreaterThan($before, (int) $tombstone->rev);
        }
        // The other study's result is untouched
        $otherResult = DB::table('initial_screening_study')->where('study_id', $other->id)->first();
        $this->assertNull($this->syncRecord('initial_screening_study', $otherResult->uuid)->deleted_at);
        $this->assertSame($before + 3, $this->projectRev($project));
    }

    public function test_deleting_a_screening_through_the_query_builder_also_leaves_tombstones(): void
    {
        $owner = $this->makeUser();
        $project = $this->makeProject($owner);
        $study = $this->makeStudy($project);
        $criterion = $this->makeCriterion($project);
        $screening = $this->makeScreening($project, $owner);
        SyncWrites::insert('study_inclusion_criteria_screening', ['study_id' => $study->id, 'inclusion_criteria_id' => $criterion->id, 'initial_screening_id' => $screening->id]);
        app(Revisions::class)->initialize($project);
        $uuid = DB::table('study_inclusion_criteria_screening')->value('uuid');

        SyncWrites::delete(DB::table('initial_screenings')->where('id', $screening->id));

        $this->assertNotNull($this->syncRecord('initial_screening', $screening->uuid)->deleted_at);
        $this->assertNotNull($this->syncRecord('screening_inclusion_criterion', $uuid)->deleted_at);
    }

    public function test_a_reference_set_to_null_by_the_database_takes_a_revision(): void
    {
        $project = $this->makeProject($this->makeUser());
        $search = SearchString::create(['project_id' => $project->id, 'database' => 'Scopus', 'string' => 'llm']);
        $study = $this->makeStudy($project, ['search_string_id' => $search->id]);
        app(Revisions::class)->initialize($project);
        $before = (int) $study->fresh()->rev;

        $search->delete();

        $this->assertNull($study->fresh()->search_string_id);
        $this->assertGreaterThan($before, (int) $study->fresh()->rev);
        $this->assertNull($this->syncRecord('study', $study->uuid)->deleted_at);
    }

    public function test_catch_up_records_rows_written_around_the_recorder(): void
    {
        $owner = $this->makeUser();
        $project = $this->makeProject($owner);
        $study = $this->makeStudy($project);
        $criterion = $this->makeCriterion($project);
        app(Revisions::class)->initialize($project);

        // Written without SyncWrites: no uuid, no revision
        DB::table('study_inclusion_criteria')->insert(['study_id' => $study->id, 'inclusion_criteria_id' => $criterion->id, 'type' => 'final']);
        DB::table('inclusion_criterias')->where('id', $criterion->id)->delete();

        app(Revisions::class)->catchUp($project->id);

        $this->assertNotNull($this->syncRecord('inclusion_criterion', $criterion->uuid)->deleted_at);
        // The pivot row was deleted by the cascade before catch-up saw it: nothing to record
        $this->assertSame(0, DB::table('study_inclusion_criteria')->count());

        $search = SearchString::create(['project_id' => $project->id, 'database' => 'Scopus', 'string' => 'llm']);
        DB::table('studies')->insert(['project_id' => $project->id, 'custom_id' => 'S9', 'name' => 'Raw']);
        app(Revisions::class)->catchUp($project->id);
        $raw = DB::table('studies')->where('custom_id', 'S9')->first();
        $this->assertNotNull($raw->uuid);
        $this->assertNotNull($this->syncRecord('study', $raw->uuid));
        $this->assertNotNull($this->syncRecord('search_string', $search->uuid));
    }

    public function test_a_collaborator_added_to_a_synced_project_gets_a_reviewer(): void
    {
        $owner = $this->makeUser();
        $project = $this->makeProject($owner);
        app(Revisions::class)->initialize($project);
        $newcomer = $this->makeUser('Carla Dias');

        $this->actingAs($owner)->postJson(route('projects.collaborators.store', $project), ['email' => $newcomer->email]);

        $reviewer = ProjectReviewer::where('project_id', $project->id)->where('user_id', $newcomer->id)->first();
        $this->assertNotNull($reviewer);
        $this->assertNotNull($this->syncRecord('reviewer', $reviewer->uuid));
    }
}
