<?php

namespace App\Http\Controllers;

use App\Sync\Devices;
use Illuminate\Http\Request;

/**
 * Desktops connected to the account (Settings → Connected desktops).
 */
class SyncDeviceController extends Controller
{
    public function destroy(Request $request, Devices $devices, int $device)
    {
        abort_unless($devices->revoke($request->user(), $device), 404);

        if ($request->expectsJson()) {
            return response()->json(['success' => true]);
        }

        return redirect()->route('settings')->with('success', 'The desktop was disconnected.');
    }
}
