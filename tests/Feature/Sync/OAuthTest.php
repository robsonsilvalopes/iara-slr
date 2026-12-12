<?php

namespace Tests\Feature\Sync;

use App\Models\User;
use App\Sync\DesktopClient;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Str;

/**
 * Sign-in of the desktop (openapi.yaml → securitySchemes): Authorization Code with PKCE S256,
 * public client, redirect to 127.0.0.1 on any port, refresh tokens, and revoking a device.
 */
class OAuthTest extends SyncApiTestCase
{
    private string $verifier;

    protected function setUp(): void
    {
        parent::setUp();
        DesktopClient::ensure();
        $this->verifier = Str::random(64);
    }

    private function challenge(): string
    {
        return rtrim(strtr(base64_encode(hash('sha256', $this->verifier, true)), '+/', '-_'), '=');
    }

    private function authorizeQuery(int $port = 53682, string $scope = 'sync', ?string $redirect = null): array
    {
        return [
            'client_id' => DesktopClient::id(),
            'redirect_uri' => $redirect ?? "http://127.0.0.1:$port/callback",
            'response_type' => 'code',
            'scope' => $scope,
            'state' => 'state-123',
            'code_challenge' => $this->challenge(),
            'code_challenge_method' => 'S256',
        ];
    }

    /** Runs the browser part (sign in, allow) and returns the code sent to the loopback redirect. */
    private function authorize(User $user, int $port = 53682, string $scope = 'sync'): string
    {
        // prompt=consent: the page is shown even if the account already allowed the desktop
        $query = $this->authorizeQuery($port, $scope) + ['prompt' => 'consent'];
        $page = $this->actingAs($user, 'web')->get('/oauth/authorize?' . http_build_query($query));
        $page->assertOk()->assertSee('Connect ' . DesktopClient::NAME)->assertSee('Allow');

        $approve = $this->actingAs($user, 'web')->post('/oauth/authorize', [
            'state' => 'state-123',
            'client_id' => DesktopClient::id(),
            'auth_token' => session('authToken'),
        ]);
        $location = (string) $approve->headers->get('Location');
        $this->assertStringStartsWith("http://127.0.0.1:$port/callback?", $location);
        parse_str((string) parse_url($location, PHP_URL_QUERY), $query);
        $this->assertSame('state-123', $query['state']);

        return $query['code'];
    }

    private function exchange(string $code, int $port = 53682)
    {
        return $this->postJson('/oauth/token', [
            'grant_type' => 'authorization_code',
            'client_id' => DesktopClient::id(),
            'redirect_uri' => "http://127.0.0.1:$port/callback",
            'code_verifier' => $this->verifier,
            'code' => $code,
        ]);
    }

    private function meta(string $accessToken, string $clientId = self::CLIENT_ID)
    {
        // The guards keep the user of the previous request: read the bearer token again
        $this->app['auth']->forgetGuards();

        return $this->withHeaders(['Authorization' => 'Bearer ' . $accessToken, 'ALR-Client-Id' => $clientId, 'Accept' => 'application/json'])
            ->get($this->syncUrl('/meta'));
    }

    public function test_the_desktop_signs_in_with_pkce_and_calls_the_api(): void
    {
        $user = $this->makeUser('Ana Souza');

        $tokens = $this->exchange($this->authorize($user))->assertOk()->json();
        $this->assertNotEmpty($tokens['access_token']);
        $this->assertNotEmpty($tokens['refresh_token']);

        $meta = $this->meta($tokens['access_token']);
        $meta->assertOk();
        $this->assertMatchesSchema($meta, 'api.json#/$defs/meta');
        $this->assertSame($user->uuid, $meta->json('user.uuid'));
        $this->assertSame('AS', $meta->json('user.initials'));
    }

    public function test_any_loopback_port_is_accepted(): void
    {
        $user = $this->makeUser();
        $this->exchange($this->authorize($user, 61001), 61001)->assertOk();
        $this->exchange($this->authorize($user, 1025), 1025)->assertOk();
    }

    public function test_redirects_outside_the_loopback_address_are_refused(): void
    {
        $user = $this->makeUser();
        foreach (['http://evil.test/callback', 'http://localhost:5000/callback', 'https://127.0.0.1.evil.test/callback'] as $redirect) {
            $response = $this->actingAs($user, 'web')->get('/oauth/authorize?' . http_build_query($this->authorizeQuery(redirect: $redirect)));
            $this->assertNotSame(200, $response->getStatusCode(), $redirect);
            $this->assertStringNotContainsString('evil', (string) $response->headers->get('Location'), $redirect);
        }
    }

    public function test_the_code_needs_the_matching_verifier(): void
    {
        $code = $this->authorize($this->makeUser());
        $this->verifier = Str::random(64);

        $this->exchange($code)->assertStatus(400);
    }

    public function test_a_plain_challenge_is_refused(): void
    {
        $query = ['code_challenge_method' => 'plain', 'code_challenge' => $this->verifier] + $this->authorizeQuery();
        $response = $this->actingAs($this->makeUser(), 'web')->get('/oauth/authorize?' . http_build_query($query));

        $this->assertNotSame(200, $response->getStatusCode());
    }

    public function test_the_refresh_token_gives_a_new_access_token(): void
    {
        $tokens = $this->exchange($this->authorize($this->makeUser()))->json();

        $refreshed = $this->postJson('/oauth/token', [
            'grant_type' => 'refresh_token',
            'client_id' => DesktopClient::id(),
            'refresh_token' => $tokens['refresh_token'],
            'scope' => 'sync',
        ])->assertOk()->json();

        $this->assertNotSame($tokens['access_token'], $refreshed['access_token']);
        $this->meta($refreshed['access_token'])->assertOk();
    }

    public function test_requests_without_a_valid_token_or_client_id_are_problems(): void
    {
        $this->assertProblem($this->meta('not-a-token'), 401, 'unauthorized');

        $tokens = $this->exchange($this->authorize($this->makeUser()))->json();
        $this->assertProblem($this->meta($tokens['access_token'], 'NOT-A-UUID'), 400, 'invalidRequest');
    }

    public function test_a_token_without_the_sync_scope_is_forbidden(): void
    {
        $tokens = $this->exchange($this->authorize($this->makeUser(), scope: ''))->json();

        $this->assertProblem($this->meta($tokens['access_token']), 403, 'forbidden');
    }

    public function test_the_connected_desktop_is_listed_and_can_be_revoked(): void
    {
        $user = $this->makeUser();
        $tokens = $this->exchange($this->authorize($user))->json();
        $this->meta($tokens['access_token'])->assertOk();

        $device = DB::table('sync_devices')->where('user_id', $user->id)->first();
        $this->assertSame(self::CLIENT_ID, $device->client_id);

        $this->app['auth']->forgetGuards();
        $this->flushHeaders();
        $this->actingAs($user, 'web')->get('/settings')->assertOk()->assertSee('Connected desktops')->assertSee(self::CLIENT_ID);

        // Someone else cannot revoke it
        $this->actingAs($this->makeUser('Other'), 'web')->delete("/settings/devices/{$device->id}")->assertNotFound();

        $this->actingAs($user, 'web')->delete("/settings/devices/{$device->id}")->assertRedirect('/settings');
        $this->assertProblem($this->meta($tokens['access_token']), 401, 'unauthorized');
        $this->postJson('/oauth/token', [
            'grant_type' => 'refresh_token',
            'client_id' => DesktopClient::id(),
            'refresh_token' => $tokens['refresh_token'],
        ])->assertStatus(400);
    }
}
