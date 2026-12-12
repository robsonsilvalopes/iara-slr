<?php

namespace App\Sync\Http\Middleware;

use App\Sync\Http\Problem;
use Closure;
use Illuminate\Http\Request;

/**
 * ALR-Schema-Version: the entity schema version the client speaks (entities.json). A version the
 * server does not serve gets 409 incompatibleVersion with the accepted versions (README section 8).
 */
class RequireSchemaVersion
{
    public function handle(Request $request, Closure $next)
    {
        $header = (string) $request->header('ALR-Schema-Version');
        $accepted = array_map('intval', config('sync.schema_versions'));

        if (!ctype_digit($header) || !in_array((int) $header, $accepted, true)) {
            throw new Problem(409, 'incompatibleVersion',
                $header === '' ? 'The ALR-Schema-Version header is missing.' : "Schema version $header is not served by this server.",
                ['schemaVersions' => $accepted]);
        }
        $request->attributes->set('schemaVersion', (int) $header);

        return $next($request);
    }
}
