<?php

namespace Tests\Feature;

use App\Jobs\ProcessFinalOpenRouterStudy;
use App\Jobs\ProcessOpenRouterStudy;
use App\Models\AvailableModel;
use App\Models\FinalScreening;
use App\Models\InitialScreening;
use App\Models\Project;
use App\Models\Study;
use App\Models\Template;
use App\Models\User;
use App\Services\ReasoningEffort;
use App\Services\StudyMarkdown;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Http\Client\Request;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Http;
use Illuminate\Support\Facades\Queue;
use PHPUnit\Framework\Attributes\DataProvider;
use Tests\TestCase;

class ScreeningReasoningEffortTest extends TestCase
{
    use RefreshDatabase;

    private User $user;
    private Project $project;
    private AvailableModel $reasoningModel;
    private AvailableModel $plainModel;
    private AvailableModel $localModel;

    protected function setUp(): void
    {
        parent::setUp();

        // No job leaves the test: screenings created here would otherwise start processing
        Queue::fake();

        $this->user = User::factory()->create(['openrouter_api_key' => 'test-key']);
        $this->project = Project::forceCreate(['name' => 'Test project', 'user_id' => $this->user->id]);
        $this->reasoningModel = $this->model('openai/test-reasoning', 'openrouter');
        $this->plainModel = $this->model('openai/test-plain', 'openrouter');
        $this->localModel = $this->model('llama-test', 'local');

        // OpenRouter: the model list (reasoning levels) and chat/completions
        Http::fake([
            ReasoningEffort::MODELS_URL => Http::response([
                'data' => [
                    ['id' => 'openai/test-reasoning', 'reasoning' => [
                        'supported_efforts' => ['xhigh', 'high', 'medium', 'low', 'minimal'],
                        'default_effort' => 'high',
                        'mandatory' => true,
                    ]],
                    ['id' => 'openai/test-plain'],
                ],
                'total_count' => 2,
                'links' => ['next' => null],
            ]),
            'openrouter.ai/api/v1/chat/completions' => Http::response([
                'choices' => [['message' => ['content' => '{"status": "include"}']]],
                'usage' => [
                    'prompt_tokens' => 100,
                    'completion_tokens' => 350,
                    'total_tokens' => 450,
                    'cost' => 0.0012,
                    'completion_tokens_details' => ['reasoning_tokens' => 300],
                ],
            ]),
        ]);
    }

    private function model(string $modelId, string $type): AvailableModel
    {
        return AvailableModel::create([
            'user_id' => $this->user->id,
            'model_id' => $modelId,
            'name' => $modelId,
            'model_json' => ['id' => $modelId],
            'type' => $type,
        ]);
    }

    private function template(string $type): Template
    {
        return Template::forceCreate([
            'project_id' => $this->project->id,
            'user_id' => $this->user->id,
            'name' => ucfirst($type) . ' template',
            'type' => $type,
            'template' => 'Screen [[title]]: [[abstract]] [[fullstudy]]',
        ]);
    }

    /** @return array<string, array{0: string, 1: string}> */
    public static function phases(): array
    {
        return [
            'initial selection' => ['initial-screenings', 'initial'],
            'final selection' => ['final-screenings', 'final'],
        ];
    }

    private function payload(string $phase, array $overrides = []): array
    {
        return array_merge([
            'nome' => 'Screening 1',
            'tipo' => 'AI OpenRouter',
            'ai_model_id' => $this->reasoningModel->id,
            'template_id' => $this->template($phase)->id,
            'temperature' => 0.1,
            'reasoning_effort' => 'medium',
            'responsavel_id' => $this->user->id,
            'data' => '2026-12-07',
        ], $overrides);
    }

    #[DataProvider('phases')]
    public function test_store_saves_the_reasoning_effort(string $route, string $phase): void
    {
        $this->actingAs($this->user)
            ->postJson("/projects/{$this->project->id}/{$route}", $this->payload($phase))
            ->assertOk()
            ->assertJsonPath('success', true)
            ->assertJsonPath('screening.reasoning_effort', 'medium');
    }

    #[DataProvider('phases')]
    public function test_store_rejects_an_unknown_level(string $route, string $phase): void
    {
        $this->actingAs($this->user)
            ->postJson("/projects/{$this->project->id}/{$route}", $this->payload($phase, ['reasoning_effort' => 'extreme']))
            ->assertStatus(422)
            ->assertJsonValidationErrors('reasoning_effort');
    }

    #[DataProvider('phases')]
    public function test_store_rejects_a_level_the_model_does_not_accept(string $route, string $phase): void
    {
        // A mandatory-reasoning model can't turn it off
        $this->actingAs($this->user)
            ->postJson("/projects/{$this->project->id}/{$route}", $this->payload($phase, ['reasoning_effort' => 'none']))
            ->assertStatus(422)
            ->assertJsonPath('success', false);

        // A model without effort selection takes no level at all
        $this->actingAs($this->user)
            ->postJson("/projects/{$this->project->id}/{$route}", $this->payload($phase, ['ai_model_id' => $this->plainModel->id]))
            ->assertStatus(422)
            ->assertJsonPath('success', false);
    }

    #[DataProvider('phases')]
    public function test_store_without_effort_keeps_it_empty(string $route, string $phase): void
    {
        $this->actingAs($this->user)
            ->postJson("/projects/{$this->project->id}/{$route}", $this->payload($phase, ['reasoning_effort' => null]))
            ->assertOk()
            ->assertJsonPath('screening.reasoning_effort', null);
    }

    #[DataProvider('phases')]
    public function test_store_ignores_the_effort_for_human_and_local_screenings(string $route, string $phase): void
    {
        $this->actingAs($this->user)
            ->postJson("/projects/{$this->project->id}/{$route}", $this->payload($phase, ['tipo' => 'Human', 'ai_model_id' => null, 'template_id' => null]))
            ->assertOk()
            ->assertJsonPath('screening.reasoning_effort', null);

        $this->actingAs($this->user)
            ->postJson("/projects/{$this->project->id}/{$route}", $this->payload($phase, ['tipo' => 'AI Local', 'ai_model_id' => $this->localModel->id, 'nome' => 'Screening 2']))
            ->assertOk()
            ->assertJsonPath('screening.reasoning_effort', null);
    }

    #[DataProvider('phases')]
    public function test_update_keeps_the_effort_and_refuses_to_change_it(string $route, string $phase): void
    {
        $id = $this->actingAs($this->user)
            ->postJson("/projects/{$this->project->id}/{$route}", $this->payload($phase))
            ->json('screening.id');

        // The date alone (what the edit modal sends) still updates
        $this->actingAs($this->user)
            ->putJson("/projects/{$this->project->id}/{$route}/{$id}", ['data' => '2026-12-08'])
            ->assertOk()
            ->assertJsonPath('screening.reasoning_effort', 'medium');

        // The same value is accepted, another one is not, an unknown one fails validation
        $this->actingAs($this->user)
            ->putJson("/projects/{$this->project->id}/{$route}/{$id}", ['data' => '2026-12-08', 'reasoning_effort' => 'medium'])
            ->assertOk();
        $this->actingAs($this->user)
            ->putJson("/projects/{$this->project->id}/{$route}/{$id}", ['data' => '2026-12-08', 'reasoning_effort' => 'high'])
            ->assertStatus(422);
        $this->actingAs($this->user)
            ->putJson("/projects/{$this->project->id}/{$route}/{$id}", ['data' => '2026-12-08', 'reasoning_effort' => 'extreme'])
            ->assertStatus(422)
            ->assertJsonValidationErrors('reasoning_effort');

        $this->actingAs($this->user)
            ->getJson("/projects/{$this->project->id}/{$route}/{$id}")
            ->assertJsonPath('data.reasoning_effort', 'medium');
        $this->actingAs($this->user)
            ->getJson("/projects/{$this->project->id}/{$route}?draw=1&start=0&length=10")
            ->assertJsonPath('data.0.reasoning_effort', 'medium');
    }

    #[DataProvider('phases')]
    public function test_available_models_list_the_levels_of_each_openrouter_model(string $route, string $phase): void
    {
        $models = collect($this->actingAs($this->user)
            ->getJson("/projects/{$this->project->id}/{$route}/available-models?tipo=" . urlencode('AI OpenRouter'))
            ->assertOk()
            ->json('data'))->keyBy('id');

        // xhigh is not offered; a mandatory model has no "none"; medium is preselected over the model's own default
        $this->assertSame(['minimal', 'low', 'medium', 'high'], $models[$this->reasoningModel->id]['reasoning_efforts']);
        $this->assertSame('medium', $models[$this->reasoningModel->id]['default_reasoning_effort']);
        $this->assertSame([], $models[$this->plainModel->id]['reasoning_efforts']);

        $local = $this->actingAs($this->user)
            ->getJson("/projects/{$this->project->id}/{$route}/available-models?tipo=" . urlencode('AI Local'))
            ->json('data.0');
        $this->assertArrayNotHasKey('reasoning_efforts', $local);
    }

    private function screening(string $phase, ?string $effort): InitialScreening|FinalScreening
    {
        $class = $phase === 'initial' ? InitialScreening::class : FinalScreening::class;

        return $class::create([
            'project_id' => $this->project->id,
            'nome' => 'Screening',
            'tipo' => 'AI OpenRouter',
            'ai_model_id' => $this->reasoningModel->id,
            'template_id' => $this->template($phase)->id,
            'temperature' => 0.1,
            'reasoning_effort' => $effort,
            'responsavel_id' => $this->user->id,
            'data' => '2026-12-07',
        ]);
    }

    private function runJob(string $phase, InitialScreening|FinalScreening $screening): Study
    {
        $study = Study::forceCreate(['project_id' => $this->project->id, 'name' => 'A study', 'abstract' => 'An abstract']);
        if ($phase === 'final') {
            $this->mock(StudyMarkdown::class, fn ($mock) => $mock->shouldReceive('fullTextFor')
                ->andReturn(['has_text' => true, 'content' => 'The full text of the study.']));
            (new ProcessFinalOpenRouterStudy($screening, $study))->handle();
        } else {
            (new ProcessOpenRouterStudy($screening, $study))->handle();
        }

        return $study;
    }

    private function chatRequests(): array
    {
        return Http::recorded(fn (Request $request) => str_contains($request->url(), '/chat/completions'))
            ->map(fn ($pair) => $pair[0])
            ->all();
    }

    #[DataProvider('phases')]
    public function test_the_request_carries_the_effort_and_the_reasoning_tokens_are_recorded(string $route, string $phase): void
    {
        $study = $this->runJob($phase, $screening = $this->screening($phase, 'low'));

        $requests = $this->chatRequests();
        $this->assertCount(1, $requests);
        $this->assertSame(['effort' => 'low'], $requests[0]['reasoning']);

        $row = DB::table($phase . '_screening_study')->where($phase . '_screening_id', $screening->id)->where('study_id', $study->id)->first();
        $this->assertSame(1, (int) $row->status);
        $this->assertSame(350, (int) $row->output_tokens);
        $this->assertSame(300, (int) $row->reasoning_tokens);
    }

    #[DataProvider('phases')]
    public function test_without_effort_the_request_has_no_reasoning_parameter(string $route, string $phase): void
    {
        $this->runJob($phase, $this->screening($phase, null));

        $requests = $this->chatRequests();
        $this->assertCount(1, $requests);
        $this->assertArrayNotHasKey('reasoning', $requests[0]->data());
        $this->assertArrayHasKey('temperature', $requests[0]->data());
    }
}
