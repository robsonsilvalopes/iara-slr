<?php

namespace Tests\Feature\Sync;

use App\Models\User;
use App\Sync\Contract\SchemaValidator;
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
