<?php

namespace App\Sync;

use App\Models\User;
use Illuminate\Http\Request;
use Illuminate\Support\Collection;
use Illuminate\Support\Facades\DB;

/**
 * Desktop installations connected to an account (README section 2: ALR-Client-Id), and their
 * revocation: revoking a device revokes its access and refresh tokens, which disconnects it.
 */
final class Devices
{
    /** Records the installation behind a sync request and ties the access token to it. */
    public function touch(User $user, string $clientId, Request $request): void
    {
        $now = now();
        $device = DB::table('sync_devices')->where('user_id', $user->id)->where('client_id', $clientId)->first();
        $fields = [
            'user_agent' => mb_substr((string) $request->userAgent(), 0, 255) ?: null,
            'ip' => $request->ip(),
            'last_seen_at' => $now,
            'updated_at' => $now,
        ];
        if ($device) {
            // At most one write a minute per device
            if (!$device->last_seen_at || now()->diffInSeconds($device->last_seen_at, true) >= 60) {
                DB::table('sync_devices')->where('id', $device->id)->update($fields);
            }
        } else {
            DB::table('sync_devices')->insert($fields + ['user_id' => $user->id, 'client_id' => $clientId, 'created_at' => $now]);
        }

        $token = $user->token();
        $tokenId = $token instanceof \Laravel\Passport\AccessToken ? $token->oauth_access_token_id : $token?->getKey();
        if ($tokenId) {
            DB::table('oauth_access_tokens')->where('id', $tokenId)->whereNull('alr_client_id')->update(['alr_client_id' => $clientId]);
        }
    }

    /** The devices of a user that still hold a valid token, most recent first. */
    public function forUser(User $user): Collection
    {
        $active = DB::table('oauth_access_tokens as t')
            ->leftJoin('oauth_refresh_tokens as r', 'r.access_token_id', '=', 't.id')
            ->where('t.user_id', $user->id)
            ->where(fn ($q) => $q->where('t.revoked', false)->where('t.expires_at', '>', now())
                ->orWhere(fn ($r) => $r->where('r.revoked', false)->where('r.expires_at', '>', now())))
            ->whereNotNull('t.alr_client_id')
            ->distinct()
            ->pluck('t.alr_client_id');

        return DB::table('sync_devices')
            ->where('user_id', $user->id)
            ->whereIn('client_id', $active)
            ->orderByDesc('last_seen_at')
            ->get();
    }

    /** Disconnects a device: revokes every token it used. */
    public function revoke(User $user, int $deviceId): bool
    {
        $device = DB::table('sync_devices')->where('id', $deviceId)->where('user_id', $user->id)->first();
        if (!$device) {
            return false;
        }

        DB::transaction(function () use ($user, $device) {
            $tokens = DB::table('oauth_access_tokens')->where('user_id', $user->id)->where('alr_client_id', $device->client_id);
            DB::table('oauth_refresh_tokens')->whereIn('access_token_id', (clone $tokens)->select('id'))->update(['revoked' => true]);
            $tokens->update(['revoked' => true]);
            DB::table('sync_devices')->where('id', $device->id)->delete();
        });

        return true;
    }
}
