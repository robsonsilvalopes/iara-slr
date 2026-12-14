<?php

namespace App\Sync\Http\Middleware;

use Closure;
use Illuminate\Http\Request;

/**
 * The OAuth server accepts the `plain` PKCE method by default. The contract asks for S256
 * (openapi.yaml → securitySchemes), so an authorization request with any other method is refused.
 */
class RequirePkceS256
{
    public function handle(Request $request, Closure $next)
    {
        if ($request->isMethod('GET') && $request->is('oauth/authorize')
            && $request->query('code_challenge_method', 'S256') !== 'S256') {
            abort(400, 'The PKCE code challenge method must be S256.');
        }

        return $next($request);
    }
}
