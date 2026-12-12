<?php

namespace App\Sync\Http\Controllers;

use App\Sync\Contract\SchemaValidator;
use App\Sync\Files;
use App\Sync\Http\Problem;
use App\Sync\ProjectSync;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Storage;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpFoundation\StreamedResponse;

/**
 * Files by SHA-256 (README section 7): HEAD/GET /projects/{uuid}/files/{sha256}, with Range, and
 * the resumable uploads under /projects/{uuid}/uploads.
 */
class FileController
{
    private const SHA256 = '/^[0-9a-f]{64}$/';

    public function __construct(private ProjectSync $projects, private Files $files)
    {
    }

    public function show(Request $request, string $project, string $sha256): Response
    {
        $project = $this->projects->find($project, $request->user());
        $stored = preg_match(self::SHA256, $sha256) ? $this->files->locate($project->id, $sha256) : null;
        if ($stored === null) {
            if ($request->isMethod('HEAD')) {
                return new Response('', 404);
            }
            throw new Problem(404, 'notFound', 'The server does not have this file.');
        }
        [$path, $size] = $stored;

        $headers = [
            'Content-Type' => 'application/pdf',
            'Accept-Ranges' => 'bytes',
            'ETag' => '"' . $sha256 . '"',
        ];
        if ($request->isMethod('HEAD')) {
            return new Response('', 200, $headers + ['Content-Length' => (string) $size]);
        }

        [$start, $end] = [0, $size - 1];
        $status = 200;
        $range = $request->header('Range');
        if ($range !== null && $size > 0) {
            if (!preg_match('/^bytes=(\d*)-(\d*)$/', trim($range), $m) || ($m[1] === '' && $m[2] === '')) {
                return $this->unsatisfiable($size);
            }
            if ($m[1] === '') { // the last N bytes
                $start = max(0, $size - (int) $m[2]);
            } else {
                $start = (int) $m[1];
                $end = $m[2] === '' ? $size - 1 : min((int) $m[2], $size - 1);
            }
            if ($start > $end || $start >= $size) {
                return $this->unsatisfiable($size);
            }
            $status = 206;
            $headers['Content-Range'] = "bytes $start-$end/$size";
        }
        $headers['Content-Length'] = (string) ($end - $start + 1);

        return new StreamedResponse(function () use ($path, $start, $end) {
            $stream = Storage::disk()->readStream($path);
            $position = 0;
            if ($start > 0) {
                $meta = stream_get_meta_data($stream);
                if ($meta['seekable'] && fseek($stream, $start) === 0) {
                    $position = $start;
                }
                while ($position < $start && !feof($stream)) { // streams that cannot seek
                    $skipped = fread($stream, min(1 << 20, $start - $position));
                    if ($skipped === false || $skipped === '') {
                        break;
                    }
                    $position += strlen($skipped);
                }
            }
            $left = $end - $start + 1;
            while ($left > 0 && !feof($stream)) {
                $chunk = fread($stream, min(1 << 20, $left));
                if ($chunk === false || $chunk === '') {
                    break;
                }
                $left -= strlen($chunk);
                echo $chunk;
                flush();
            }
            fclose($stream);
        }, $status, $headers);
    }

    public function startUpload(Request $request, SchemaValidator $validator, string $project): JsonResponse
    {
        $user = $request->user();
        $project = $this->projects->find($project, $user);
        $body = json_decode($request->getContent(), false);
        $errors = $validator->errors($body, 'api.json#/$defs/startUpload');
        if ($errors) {
            throw new Problem(422, 'invalidRequest', implode('; ', $errors));
        }

        [$state, $status] = $this->files->start($project, $user->id, $body->sha256, (int) $body->size, $body->contentType);

        return response()->json($state, $status);
    }

    public function showUpload(Request $request, string $project, string $upload): JsonResponse
    {
        $project = $this->projects->find($project, $request->user());
        $row = $this->files->upload($project, $upload);
        if (now()->greaterThan($row->expires_at)) {
            $this->files->discard($row);
            throw new Problem(404, 'notFound', 'The upload expired.');
        }

        return response()->json($this->files->state($row));
    }

    public function putChunk(Request $request, string $project, string $upload): JsonResponse
    {
        $project = $this->projects->find($project, $request->user());

        return response()->json($this->files->putChunk($project, $upload, $request->header('Content-Range'), $request->getContent()));
    }

    public function completeUpload(Request $request, string $project, string $upload): JsonResponse
    {
        $project = $this->projects->find($project, $request->user());

        return response()->json($this->files->complete($project, $upload));
    }

    private function unsatisfiable(int $size): Response
    {
        $problem = new Problem(416, 'invalidRequest', 'The range is outside the file.', [], ['Content-Range' => "bytes */$size"]);

        return $problem->toResponse();
    }
}
