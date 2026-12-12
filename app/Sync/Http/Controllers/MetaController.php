<?php

namespace App\Sync\Http\Controllers;

use App\Sync\Http\Serializer;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\Request;

/**
 * GET /meta: API version, accepted schema versions, limits and the account of the token.
 */
class MetaController
{
    public function __invoke(Request $request): JsonResponse
    {
        $limits = config('sync.limits');

        return response()->json([
            'apiVersion' => '1.0',
            'schemaVersions' => array_map('intval', config('sync.schema_versions')),
            'server' => [
                'name' => (string) config('app.name'),
                'version' => (string) config('sync.server_version'),
            ],
            'limits' => [
                'maxBatchChanges' => $limits['max_batch_changes'],
                'maxBatchBytes' => $limits['max_batch_bytes'],
                'maxPageSize' => $limits['max_page_size'],
                'maxFileBytes' => $limits['max_file_bytes'],
                'chunkBytes' => $limits['chunk_bytes'],
            ],
            'user' => Serializer::user($request->user()),
        ]);
    }
}
