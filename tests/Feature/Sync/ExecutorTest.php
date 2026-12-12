<?php

namespace Tests\Feature\Sync;

use App\Jobs\ProcessExtractionOpenRouter;
use App\Jobs\ProcessFinalOpenRouterStudy;
use App\Jobs\ProcessOpenRouter;
use App\Jobs\ProcessOpenRouterStudy;
use App\Jobs\ProcessQualityAssessment;
use App\Models\Extraction;
use App\Models\FinalScreening;
use App\Models\QualityAssessment;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Http;
use Illuminate\Support\Facades\Queue;
use Tests\TestCase;

/**
 * The executor of a run (README section 2): the web queue never processes a run a desktop owns.
 */
class ExecutorTest extends TestCase
{
    use RefreshDatabase;
    use SyncFixtures;

    private const CLIENT = 'client:0190f0c2-0000-7000-8000-00000000c11e';

    protected function setUp(): void
    {
        parent::setUp();
        Queue::fake();
        Http::fake();
    }

    public function test_runs_saved_by_the_web_are_processed_by_the_server_unless_human(): void
    {
        $owner = $this->makeUser();
        $project = $this->makeProject($owner);

        $this->assertSame('server', $this->makeScreening($project, $owner, ['tipo' => 'AI OpenRouter'])->executor);
        $this->assertNull($this->makeScreening($project, $owner, ['tipo' => 'Human'])->executor);

        $assessment = QualityAssessment::create([
            'project_id' => $project->id, 'name' => 'QA', 'type' => 'AI Local', 'responsible_id' => $owner->id, 'date' => '2026-12-01',
        ]);
        $this->assertSame('server', $assessment->executor);

        // Changing the kind on the web keeps the rule
        $human = $this->makeScreening($project, $owner, ['tipo' => 'AI Local']);
        $human->update(['tipo' => 'Human']);
        $this->assertNull($human->fresh()->executor);
    }

    public function test_a_desktop_executor_is_kept_when_the_run_is_saved(): void
    {
        $owner = $this->makeUser();
        $screening = $this->makeScreening($this->makeProject($owner), $owner, ['tipo' => 'AI OpenRouter']);
        $screening->forceFill(['executor' => self::CLIENT])->save();
        $screening->update(['nome' => 'Renamed']);

        $this->assertSame(self::CLIENT, $screening->fresh()->executor);
        $this->assertTrue($screening->fresh()->processedByClient());
    }

    public function test_the_queue_skips_runs_processed_by_a_desktop(): void
    {
        $owner = $this->makeUser();
        $owner->forceFill(['openrouter_api_key' => 'sk-test'])->save();
        $project = $this->makeProject($owner);
        $study = $this->makeStudy($project, ['status_duplicados_exclusao' => true]);

        $screening = $this->makeScreening($project, $owner, ['tipo' => 'AI OpenRouter']);
        $screening->forceFill(['executor' => self::CLIENT])->save();
        $final = FinalScreening::create(['project_id' => $project->id, 'nome' => 'F', 'tipo' => 'AI OpenRouter', 'responsavel_id' => $owner->id, 'data' => '2026-12-01']);
        $final->forceFill(['executor' => self::CLIENT])->save();
        $extraction = Extraction::create(['project_id' => $project->id, 'nome' => 'E', 'tipo' => 'AI OpenRouter', 'responsavel_id' => $owner->id, 'data' => '2026-12-01']);
        $extraction->forceFill(['executor' => self::CLIENT])->save();
        $assessment = QualityAssessment::create(['project_id' => $project->id, 'name' => 'QA', 'type' => 'AI OpenRouter', 'responsible_id' => $owner->id, 'date' => '2026-12-01']);
        $assessment->forceFill(['executor' => self::CLIENT])->save();

        (new ProcessOpenRouter($screening))->handle();
        (new ProcessOpenRouterStudy($screening, $study))->handle();
        (new ProcessFinalOpenRouterStudy($final, $study))->handle();
        (new ProcessExtractionOpenRouter($extraction))->handle();
        (new ProcessQualityAssessment($assessment))->handle();

        Queue::assertNothingPushed();
        Http::assertNothingSent();
        $this->assertSame(0, DB::table('initial_screening_study')->count());
        $this->assertSame(0, DB::table('final_screening_study')->count());
    }
}
