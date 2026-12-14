<?php

namespace Tests\Feature\Sync;

use App\Models\Project;
use App\Models\User;
use App\Sync\Contract\SchemaValidator;
use App\Sync\ProjectSync;
use App\Sync\Revisions;
use Illuminate\Support\Str;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\Queue;
use Illuminate\Testing\TestResponse;
use Laravel\Passport\Passport;
use Tests\TestCase;

/**
 * Base of the sync API tests: requests as a desktop (token with the sync scope, ALR-Client-Id,
 * ALR-Schema-Version) and validation of the responses against the contract's schemas.
 */
abstract class SyncApiTestCase extends TestCase
{
    use RefreshDatabase;
    use SyncFixtures;

    protected const CLIENT_ID = '0190f0c2-0000-7000-8000-00000000c11e';

    protected function setUp(): void
    {
        parent::setUp();
        Queue::fake();
        $this->withoutVite();
        config(['sync.enabled' => true]);
    }

    protected function syncHeaders(string $clientId = self::CLIENT_ID): array
    {
        return ['ALR-Client-Id' => $clientId, 'ALR-Schema-Version' => '1', 'Accept' => 'application/json'];
    }

    /** Requests as $user from a desktop, with a token holding the sync scope. */
    protected function asDesktop(User $user, string $clientId = self::CLIENT_ID): static
    {
        Passport::actingAs($user, ['sync'], 'api');

        return $this->withHeaders($this->syncHeaders($clientId));
    }

    protected function syncUrl(string $path): string
    {
        return '/api/sync/v1' . $path;
    }

    /** Switches the desktop's account between requests. */
    protected function actAs(User $user, string $clientId = self::CLIENT_ID): static
    {
        $this->app['auth']->forgetGuards();
        $this->flushHeaders();

        return $this->asDesktop($user, $clientId);
    }

    /** Makes a project serve the sync (as its first sync request does). */
    protected function activate(Project $project): Project
    {
        app(ProjectSync::class)->prepare($project);

        return $project->refresh();
    }

    /** The reviewer uuid of a member. */
    protected function reviewerOf(Project $project, User $user): string
    {
        return app(Revisions::class)->reviewerFor($project->id, $user->id)->uuid;
    }

    /** One change of a push request (change.json → pushChange). */
    protected function change(string $entity, string $uuid, string $op, array $fields, string $reviewerUuid, ?int $baseRev = null, ?array $base = null): array
    {
        $change = [
            'entity' => $entity,
            'uuid' => $uuid,
            'op' => $op,
            'baseRev' => $baseRev,
            'fields' => (object) $fields,
            'changedAt' => '2026-12-12T10:00:00.000Z',
            'reviewerUuid' => $reviewerUuid,
        ];
        if ($base !== null) {
            $change['base'] = (object) $base;
        }

        return $change;
    }

    /** POST /changes, checked against the push response schema when it succeeds. */
    protected function push(Project $project, array $changes, ?string $batchId = null): TestResponse
    {
        $response = $this->postJson($this->syncUrl("/projects/{$project->uuid}/changes"), [
            'batchId' => $batchId ?? (string) Str::uuid7(),
            'changes' => $changes,
        ]);
        if ($response->getStatusCode() === 200) {
            $this->assertMatchesSchema($response, 'api.json#/$defs/pushResponse');
        }

        return $response;
    }

    /** GET /changes, checked against the page schema; follows every page when $all. */
    protected function pull(Project $project, ?string $since = null, array $query = []): TestResponse
    {
        $query = array_filter(['since' => $since] + $query, fn ($v) => $v !== null);
        $response = $this->getJson($this->syncUrl("/projects/{$project->uuid}/changes") . ($query ? '?' . http_build_query($query) : ''));
        if ($response->getStatusCode() === 200) {
            $this->assertMatchesSchema($response, 'api.json#/$defs/changesPage');
        }

        return $response;
    }

    protected static function uuid(): string
    {
        return (string) Str::uuid7();
    }

    /** The response body matches the schema (a reference relative to sync-api/schemas). */
    protected function assertMatchesSchema(TestResponse $response, string $schema): void
    {
        $data = json_decode($response->getContent(), false, 512, JSON_THROW_ON_ERROR);
        $errors = app(SchemaValidator::class)->errors($data, $schema);

        $this->assertSame([], $errors, "Response does not match $schema:\n" . $response->getContent());
    }

    /** A problem+json error with the given status and code, valid against the schema. */
    protected function assertProblem(TestResponse $response, int $status, string $code): void
    {
        $response->assertStatus($status);
        $this->assertStringStartsWith('application/problem+json', (string) $response->headers->get('Content-Type'));
        $this->assertSame($code, $response->json('code'), $response->getContent());
        $this->assertMatchesSchema($response, 'api.json#/$defs/problem');
    }
}
