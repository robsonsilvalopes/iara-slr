<?php

namespace App\Providers;

use App\Sync\Revisions;
use Illuminate\Cache\RateLimiting\Limit;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\RateLimiter;
use Illuminate\Support\Facades\Route;
use Illuminate\Support\ServiceProvider;
use Laravel\Passport\Passport;

/**
 * Desktop sync (sync-api/README.md): the OAuth server for the desktop and the /api/sync/v1
 * routes. With SYNC_API_ENABLED off, neither the OAuth routes nor the API exist.
 */
class SyncServiceProvider extends ServiceProvider
{
    public function register(): void
    {
        $this->app->singleton(Revisions::class);

        if (!config('sync.enabled')) {
            Passport::ignoreRoutes();
        }
    }

    public function boot(): void
    {
        // Authorization Code + PKCE, public client, scope `sync` (openapi.yaml → securitySchemes)
        Passport::tokensCan([
            'sync' => 'Read and change, through the desktop sync, the projects your account can open',
        ]);
        Passport::authorizationView('sync.authorize');
        Passport::tokensExpireIn(now()->addHour());
        Passport::refreshTokensExpireIn(now()->addDays(180));

        if (!config('sync.enabled')) {
            return;
        }

        $this->app['router']->pushMiddlewareToGroup('web', \App\Sync\Http\Middleware\RequirePkceS256::class);

        RateLimiter::for('sync', fn (Request $request) => Limit::perMinute(600)->by($request->user()?->id ?: $request->ip()));

        Route::middleware('api')
            ->prefix('api/sync/v1')
            ->name('sync.')
            ->group(base_path('routes/sync.php'));
    }
}
