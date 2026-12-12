<?php

namespace App\Sync;

use Laravel\Passport\Client;

/**
 * The OAuth client of the desktop app: public (no secret, PKCE S256), Authorization Code with
 * refresh tokens, redirect to the loopback address on any port (RFC 8252; the OAuth server
 * ignores the port of 127.0.0.1 and [::1] redirect URIs).
 */
final class DesktopClient
{
    public const NAME = 'AI LitReview Desktop';

    public const REDIRECT_URIS = ['http://127.0.0.1/callback', 'http://[::1]/callback'];

    public static function id(): string
    {
        return (string) config('sync.oauth_client_id');
    }

    /** Creates the client, or brings an existing one back to these settings. */
    public static function ensure(): Client
    {
        $client = Client::query()->find(self::id()) ?? new Client(['id' => self::id()]);
        $client->forceFill([
            'name' => self::NAME,
            'secret' => null,
            'provider' => 'users',
            'redirect_uris' => self::REDIRECT_URIS,
            'grant_types' => ['authorization_code', 'refresh_token'],
            'revoked' => false,
        ])->save();

        return $client;
    }
}
