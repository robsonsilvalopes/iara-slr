<?php

namespace Tests\Feature\Sync;

use App\Models\AvailableModel;
use App\Models\InclusionCriteria;
use App\Models\Project;
use App\Models\Study;
use App\Models\User;
use Illuminate\Support\Facades\DB;

/**
 * POST /projects/{uuid}/changes (README section 5): insert, per-field merge, conflicts,
 * tombstones, batchId idempotency and who may change what (section 6).
 */
class PushTest extends SyncApiTestCase
{
    private User $ana;
    private User $bruno;
    private Project $project;
    private string $anaReviewer;
    private string $brunoReviewer;

    protected function setUp(): void
    {
        parent::setUp();
        $this->ana = $this->makeUser('Ana Souza');
        $this->bruno = $this->makeUser('Bruno Lima');
        $this->project = $this->makeProject($this->ana);
        $this->addCollaborator($this->project, $this->bruno);
        $this->activate($this->project);
        $this->anaReviewer = $this->reviewerOf($this->project, $this->ana);
        $this->brunoReviewer = $this->reviewerOf($this->project, $this->bruno);
        $this->asDesktop($this->ana);
    }

    // ------------------------------------------------------------------------------------------
    // insert

    public function test_insert_creates_the_record_with_the_client_uuid(): void
    {
        $uuid = self::uuid();
        $response = $this->push($this->project, [
            $this->change('study', $uuid, 'insert', [
                'custom_id' => 'S1', 'name' => 'Local study', 'year' => 2024,
                'duplicates_status' => 0, 'initial_status' => 1, 'initial_origin' => 'human',
            ], $this->anaReviewer),
        ]);

        $response->assertOk()->assertJsonPath('results.0.status', 'accepted');
        $study = Study::where('uuid', $uuid)->firstOrFail();
        $this->assertSame('Local study', $study->name);
        $this->assertSame($this->project->id, (int) $study->project_id);
        $this->assertTrue($study->status_selecao_inicial);
        $this->assertFalse($study->status_duplicados_exclusao);
        $sync = $this->syncRecord('study', $uuid);
        $this->assertSame((int) $sync->rev, $response->json('results.0.rev'));
        $this->assertSame($this->anaReviewer, $sync->updated_by);
    }

    public function test_insert_of_an_existing_uuid_is_invalid(): void
    {
        $study = $this->makeStudy($this->project);
        $this->push($this->project, [
            $this->change('study', $study->uuid, 'insert', ['custom_id' => 'S9', 'name' => 'Again'], $this->anaReviewer),
        ])->assertJsonPath('results.0.status', 'invalid')->assertJsonPath('results.0.code', 'alreadyExists');
    }

    public function test_insert_with_a_taken_unique_key_is_a_duplicate(): void
    {
        $study = $this->makeStudy($this->project);
        $criterion = $this->makeCriterion($this->project);
        $existing = self::uuid();
        $this->push($this->project, [
            $this->change('study_inclusion_criterion', $existing, 'insert', ['study_uuid' => $study->uuid, 'criterion_uuid' => $criterion->uuid, 'type' => 'initial'], $this->anaReviewer),
        ])->assertJsonPath('results.0.status', 'accepted');

        $this->push($this->project, [
            $this->change('study_inclusion_criterion', self::uuid(), 'insert', ['study_uuid' => $study->uuid, 'criterion_uuid' => $criterion->uuid, 'type' => 'initial'], $this->anaReviewer),
        ])->assertJsonPath('results.0.status', 'duplicate')->assertJsonPath('results.0.existingUuid', $existing);
    }

    public function test_a_taken_custom_id_is_normalized_to_the_next_free_one(): void
    {
        $this->makeStudy($this->project); // S1
        $uuid = self::uuid();
        $response = $this->push($this->project, [
            $this->change('study', $uuid, 'insert', ['custom_id' => 'S1', 'name' => 'Local'], $this->anaReviewer),
        ]);

        $response->assertJsonPath('results.0.status', 'accepted')->assertJsonPath('results.0.normalized.custom_id', 'S2');
        $this->assertSame('S2', Study::where('uuid', $uuid)->value('custom_id'));
    }

    public function test_a_reference_missing_on_the_server_is_invalid(): void
    {
        $this->push($this->project, [
            $this->change('study_inclusion_criterion', self::uuid(), 'insert', ['study_uuid' => self::uuid(), 'criterion_uuid' => self::uuid(), 'type' => 'initial'], $this->anaReviewer),
        ])->assertJsonPath('results.0.status', 'invalid')->assertJsonPath('results.0.code', 'missingReference');
    }

    public function test_a_change_against_the_schema_is_invalid_and_does_not_stop_the_batch(): void
    {
        $ok = self::uuid();
        $response = $this->push($this->project, [
            $this->change('study', self::uuid(), 'insert', ['name' => 'No custom id'], $this->anaReviewer),
            $this->change('study', $ok, 'insert', ['custom_id' => 'S5', 'name' => 'Fine'], $this->anaReviewer),
        ]);

        $response->assertJsonPath('results.0.status', 'invalid')->assertJsonPath('results.0.code', 'schema')
            ->assertJsonPath('results.1.status', 'accepted');
        $this->assertTrue(Study::where('uuid', $ok)->exists());
    }

    // ------------------------------------------------------------------------------------------
    // update: per-field merge

    public function test_update_applies_fields_whose_server_value_is_the_base(): void
    {
        $study = $this->makeStudy($this->project, ['name' => 'Old', 'year' => 2020]);
        $rev = (int) $this->syncRecord('study', $study->uuid)->rev;

        $response = $this->push($this->project, [
            $this->change('study', $study->uuid, 'update', ['name' => 'New', 'year' => 2021], $this->anaReviewer, $rev, ['name' => 'Old', 'year' => 2020.0]),
        ]);

        $response->assertJsonPath('results.0.status', 'accepted');
        $this->assertGreaterThan($rev, $response->json('results.0.rev'));
        $study->refresh();
        $this->assertSame('New', $study->name);
        $this->assertSame(2021, (int) $study->year);
    }

    public function test_update_reports_the_conflicting_fields_and_applies_the_others(): void
    {
        $study = $this->makeStudy($this->project, ['name' => 'Old', 'notes' => 'base']);
        $rev = (int) $this->syncRecord('study', $study->uuid)->rev;
        // Someone on the web changed the notes meanwhile
        $study->update(['notes' => 'web']);

        $response = $this->push($this->project, [
            $this->change('study', $study->uuid, 'update', ['name' => 'Desktop', 'notes' => 'desktop'], $this->anaReviewer, $rev, ['name' => 'Old', 'notes' => 'base']),
        ]);

        $response->assertJsonPath('results.0.status', 'conflict')
            ->assertJsonPath('results.0.conflict.kind', 'fields')
            ->assertJsonPath('results.0.conflict.fields', ['notes'])
            ->assertJsonPath('results.0.applied', ['name'])
            ->assertJsonPath('results.0.conflict.server.fields.notes', 'web')
            ->assertJsonPath('results.0.conflict.server.fields.name', 'Desktop');
        $this->assertNotNull($response->json('results.0.rev'));
        $this->assertSame('Desktop', $study->fresh()->name);
        $this->assertSame('web', $study->fresh()->notes);
    }

    public function test_update_to_the_value_the_server_already_has_is_accepted(): void
    {
        $study = $this->makeStudy($this->project, ['notes' => 'same']);
        $rev = (int) $this->syncRecord('study', $study->uuid)->rev;

        $this->push($this->project, [
            $this->change('study', $study->uuid, 'update', ['notes' => 'same'], $this->anaReviewer, $rev, ['notes' => 'older']),
        ])->assertJsonPath('results.0.status', 'accepted')->assertJsonPath('results.0.rev', $rev);
    }

    public function test_json_values_compare_by_content(): void
    {
        $this->project->update(['question_framework_elements' => ['P' => 'People', 'I' => 'LLM']]);
        $rev = (int) $this->syncRecord('project', $this->project->uuid)->rev;

        $this->push($this->project, [
            $this->change('project', $this->project->uuid, 'update', ['question_framework_elements' => ['P' => 'Patients']], $this->anaReviewer, $rev,
                ['question_framework_elements' => ['I' => 'LLM', 'P' => 'People']]),
        ])->assertJsonPath('results.0.status', 'accepted');
        $this->assertSame(['P' => 'Patients'], $this->project->fresh()->question_framework_elements);
    }

    public function test_update_of_an_unknown_record_is_invalid_and_of_a_deleted_one_a_conflict(): void
    {
        $study = $this->makeStudy($this->project);
        $rev = (int) $this->syncRecord('study', $study->uuid)->rev;
        $study->delete();

        $response = $this->push($this->project, [
            $this->change('study', self::uuid(), 'update', ['name' => 'X'], $this->anaReviewer, 1, ['name' => 'Y']),
            $this->change('study', $study->uuid, 'update', ['name' => 'X'], $this->anaReviewer, $rev, ['name' => 'A study']),
        ]);

        $response->assertJsonPath('results.0.status', 'invalid')->assertJsonPath('results.0.code', 'unknownRecord')
            ->assertJsonPath('results.1.status', 'conflict')
            ->assertJsonPath('results.1.conflict.kind', 'deletedRemotely')
            ->assertJsonPath('results.1.conflict.server.deleted', true);
    }

    // ------------------------------------------------------------------------------------------
    // delete and tombstones

    public function test_delete_tombstones_the_record_and_its_dependents(): void
    {
        $study = $this->makeStudy($this->project);
        $criterion = $this->makeCriterion($this->project);
        $link = self::uuid();
        $this->push($this->project, [
            $this->change('study_inclusion_criterion', $link, 'insert', ['study_uuid' => $study->uuid, 'criterion_uuid' => $criterion->uuid, 'type' => 'final'], $this->anaReviewer),
        ]);
        $cursor = 'r' . $this->projectRev($this->project);
        $rev = (int) $this->syncRecord('study', $study->uuid)->rev;

        $response = $this->push($this->project, [$this->change('study', $study->uuid, 'delete', [], $this->anaReviewer, $rev)]);

        $response->assertJsonPath('results.0.status', 'accepted');
        $this->assertNull(Study::find($study->id));
        $changes = collect($this->pull($this->project, $cursor)->json('changes'))->keyBy('uuid');
        $this->assertTrue($changes[$study->uuid]['deleted']);
        $this->assertTrue($changes[$link]['deleted']);
        $this->assertArrayNotHasKey('fields', $changes[$link]);
    }

    public function test_delete_is_idempotent_and_conflicts_with_a_newer_edit(): void
    {
        $study = $this->makeStudy($this->project);
        $rev = (int) $this->syncRecord('study', $study->uuid)->rev;
        $study->update(['notes' => 'edited on the web']);

        $response = $this->push($this->project, [
            $this->change('study', $study->uuid, 'delete', [], $this->anaReviewer, $rev),
            $this->change('study', self::uuid(), 'delete', [], $this->anaReviewer, 3),
        ]);

        $response->assertJsonPath('results.0.status', 'conflict')
            ->assertJsonPath('results.0.conflict.kind', 'editedRemotely')
            ->assertJsonPath('results.0.conflict.server.fields.notes', 'edited on the web')
            ->assertJsonPath('results.1.status', 'accepted');
        $this->assertNotNull(Study::find($study->id));
    }

    // ------------------------------------------------------------------------------------------
    // batchId

    public function test_the_same_batch_returns_the_stored_response_without_applying_again(): void
    {
        $batch = self::uuid();
        $changes = [$this->change('inclusion_criterion', self::uuid(), 'insert', ['custom_id' => 'IC1', 'inclusion_criteria' => 'Uses LLMs'], $this->anaReviewer)];

        $first = $this->push($this->project, $changes, $batch)->assertOk();
        $revAfterFirst = $this->projectRev($this->project);
        $second = $this->push($this->project, $changes, $batch)->assertOk();

        $this->assertSame($first->getContent(), $second->getContent());
        $this->assertSame(1, InclusionCriteria::where('project_id', $this->project->id)->count());
        $this->assertSame($revAfterFirst, $this->projectRev($this->project));
    }

    public function test_a_batch_id_reused_with_other_changes_is_refused(): void
    {
        $batch = self::uuid();
        $this->push($this->project, [$this->change('inclusion_criterion', self::uuid(), 'insert', ['custom_id' => 'IC1', 'inclusion_criteria' => 'A'], $this->anaReviewer)], $batch);

        $this->assertProblem(
            $this->push($this->project, [$this->change('inclusion_criterion', self::uuid(), 'insert', ['custom_id' => 'IC2', 'inclusion_criteria' => 'B'], $this->anaReviewer)], $batch),
            409, 'batchIdReused'
        );
    }

    public function test_a_batch_over_the_limits_is_refused(): void
    {
        config(['sync.limits.max_batch_changes' => 1]);
        $change = fn () => $this->change('inclusion_criterion', self::uuid(), 'insert', ['custom_id' => 'IC1', 'inclusion_criteria' => 'A'], $this->anaReviewer);

        $this->assertProblem($this->push($this->project, [$change(), $change()]), 413, 'batchTooLarge');
        $this->assertProblem($this->postJson($this->syncUrl("/projects/{$this->project->uuid}/changes"), ['batchId' => 'nope', 'changes' => [$change()]]), 422, 'invalidRequest');
    }

    // ------------------------------------------------------------------------------------------
    // Permissions (README section 6)

    public function test_only_the_owner_changes_owner_records(): void
    {
        $study = $this->makeStudy($this->project);
        $rev = (int) $this->syncRecord('study', $study->uuid)->rev;

        $this->actAs($this->bruno);
        $this->push($this->project, [
            $this->change('study', $study->uuid, 'update', ['name' => 'Mine'], $this->brunoReviewer, $rev, ['name' => 'A study']),
            $this->change('initial_screening', self::uuid(), 'insert', ['name' => 'Bruno run', 'kind' => 'human', 'scope' => 'all', 'reviewer_uuid' => $this->brunoReviewer, 'date' => '2026-12-12'], $this->brunoReviewer),
        ])->assertJsonPath('results.0.status', 'forbidden')->assertJsonPath('results.0.code', 'notOwner')
            ->assertJsonPath('results.1.status', 'forbidden')->assertJsonPath('results.1.code', 'notOwner');
        $this->assertSame('A study', $study->fresh()->name);
    }

    public function test_human_run_results_are_written_by_the_responsible_account_only(): void
    {
        $study = $this->makeStudy($this->project);
        $screening = $this->makeScreening($this->project, $this->bruno);
        $result = fn () => $this->change('initial_screening_study', self::uuid(), 'insert', ['screening_uuid' => $screening->uuid, 'study_uuid' => $study->uuid, 'status' => 1], $this->anaReviewer);

        // Not even the owner writes in Bruno's run
        $this->push($this->project, [$result()])->assertJsonPath('results.0.status', 'forbidden')->assertJsonPath('results.0.code', 'notRunWriter');

        $this->actAs($this->bruno);
        $response = $this->push($this->project, [
            $this->change('initial_screening_study', self::uuid(), 'insert', ['screening_uuid' => $screening->uuid, 'study_uuid' => $study->uuid, 'status' => 1], $this->brunoReviewer),
        ]);
        $this->assertSame('accepted', $response->json('results.0.status'), $response->getContent());
        $this->assertSame(1, (int) DB::table('initial_screening_study')->where('initial_screening_id', $screening->id)->value('status'));
    }

    public function test_ai_run_results_are_written_only_by_its_executor(): void
    {
        $study = $this->makeStudy($this->project);
        $onServer = $this->makeScreening($this->project, $this->ana, ['tipo' => 'AI OpenRouter']);
        $onDesktop = $this->makeScreening($this->project, $this->ana, ['tipo' => 'AI OpenRouter']);
        $onDesktop->forceFill(['executor' => 'client:' . self::CLIENT_ID])->save();
        $result = fn ($run) => $this->change('initial_screening_study', self::uuid(), 'insert', ['screening_uuid' => $run->uuid, 'study_uuid' => $study->uuid, 'status' => 0], $this->anaReviewer);

        $this->assertSame('server', $onServer->fresh()->executor);
        $this->push($this->project, [$result($onServer), $result($onDesktop)])
            ->assertJsonPath('results.0.status', 'forbidden')->assertJsonPath('results.0.code', 'executorMismatch')
            ->assertJsonPath('results.1.status', 'accepted');

        // Another installation of the same account is not the executor
        $this->actAs($this->ana, '0190f0c2-0000-7000-8000-0000000000aa');
        $this->push($this->project, [$result($onDesktop)])->assertJsonPath('results.0.code', 'executorMismatch');
    }

    public function test_a_desktop_executor_must_be_an_installation_of_the_responsible_person(): void
    {
        $run = fn (string $executor, string $reviewer) => $this->change('initial_screening', self::uuid(), 'insert', [
            'name' => 'AI run', 'kind' => 'openRouter', 'scope' => 'all', 'model_id' => 'openai/gpt-5', 'model_name' => 'GPT-5',
            'reviewer_uuid' => $reviewer, 'date' => '2026-12-12', 'executor' => $executor,
        ], $this->anaReviewer);

        $response = $this->push($this->project, [
            $run('client:' . self::CLIENT_ID, $this->anaReviewer),
            $run('client:' . self::CLIENT_ID, $this->brunoReviewer), // Ana's desktop cannot spend Bruno's key
        ]);

        $response->assertJsonPath('results.0.status', 'accepted')
            ->assertJsonPath('results.1.status', 'forbidden')->assertJsonPath('results.1.code', 'executorMismatch');
        // The model is resolved in the responsible person's available models
        $model = AvailableModel::where('user_id', $this->ana->id)->where('model_id', 'openai/gpt-5')->firstOrFail();
        $this->assertSame('GPT-5', $model->name);
        $this->assertSame($model->id, (int) DB::table('initial_screenings')->where('uuid', $response->json('results.0.uuid'))->value('ai_model_id'));
    }

    public function test_a_reviewer_without_a_web_account_cannot_be_responsible(): void
    {
        $local = self::uuid();
        $response = $this->push($this->project, [
            $this->change('reviewer', $local, 'insert', ['name' => 'Carla'], $this->anaReviewer),
            $this->change('initial_screening', self::uuid(), 'insert', ['name' => 'Carla run', 'kind' => 'human', 'scope' => 'all', 'reviewer_uuid' => $local, 'date' => '2026-12-12'], $this->anaReviewer),
        ]);

        $response->assertJsonPath('results.0.status', 'accepted')
            ->assertJsonPath('results.1.status', 'invalid')->assertJsonPath('results.1.code', 'missingReference');
    }

    public function test_only_the_linked_account_changes_a_reviewer(): void
    {
        $rev = (int) $this->syncRecord('reviewer', $this->brunoReviewer)->rev;
        $this->push($this->project, [
            $this->change('reviewer', $this->brunoReviewer, 'update', ['initials' => 'XX'], $this->anaReviewer, $rev, ['initials' => 'BL']),
        ])->assertJsonPath('results.0.status', 'forbidden')->assertJsonPath('results.0.code', 'notReviewerOwner');

        $this->actAs($this->bruno);
        $this->push($this->project, [
            $this->change('reviewer', $this->brunoReviewer, 'update', ['initials' => 'BRL'], $this->brunoReviewer, $rev, ['initials' => 'BL']),
        ])->assertJsonPath('results.0.status', 'accepted');
    }

    public function test_evidence_travels_with_field_uuids_and_is_stored_with_ids(): void
    {
        $study = $this->makeStudy($this->project);
        $field = \App\Models\ExtractionData::create(['project_id' => $this->project->id, 'custom_id' => 'EF1', 'name' => 'Method']);
        $extraction = \App\Models\Extraction::create(['project_id' => $this->project->id, 'nome' => 'Extraction', 'tipo' => 'Human', 'responsavel_id' => $this->ana->id, 'data' => '2026-12-01']);
        $uuid = self::uuid();

        $this->push($this->project, [
            $this->change('extraction_study', $uuid, 'insert', ['extraction_uuid' => $extraction->uuid, 'study_uuid' => $study->uuid, 'evidence' => [$field->uuid => ['a quote']]], $this->anaReviewer),
        ])->assertJsonPath('results.0.status', 'accepted');

        $stored = json_decode(DB::table('extraction_study')->where('uuid', $uuid)->value('evidence'), true);
        $this->assertSame([(string) $field->id => ['a quote']], $stored);
        $record = $this->getJson($this->syncUrl("/projects/{$this->project->uuid}/records/extraction_study/$uuid"));
        $record->assertOk()->assertJsonPath("fields.evidence.{$field->uuid}", ['a quote']);
        $this->assertMatchesSchema($record, 'change.json#/$defs/record');
    }
}
