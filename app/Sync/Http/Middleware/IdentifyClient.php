<?php

namespace App\Sync\Http\Middleware;

use App\Sync\Devices;
use App\Sync\Http\Problem;
use Closure;
use Illuminate\Http\Request;

/**
 * Every sync request carries ALR-Client-Id, the uuid of the desktop installation (openapi.yaml).
 * It identifies the device in the list of connected desktops and the executor `client:<id>`.
 */
class IdentifyClient
{
    public const UUID = '/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/';

    public function __construct(private Devices $devices)
    {
    }

    public function handle(Request $request, Closure $next)
    {
        $clientId = (string) $request->header('ALR-Client-Id');
        if (!preg_match(self::UUID, $clientId)) {
            throw new Problem(400, 'invalidRequest', 'The ALR-Client-Id header must be the uuid of the installation, in lower case.');
        }

        $this->devices->touch($request->user(), $clientId, $request);
        $request->attributes->set('alrClientId', $clientId);

        return $next($request);
    }
}
